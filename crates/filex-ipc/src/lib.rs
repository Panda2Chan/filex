//! FileX 本地跨进程通信层
//!
//! - Windows 使用 Named Pipe（`\\.\pipe\filex-index-v1`）连接 SYSTEM 权限后台服务与普通权限悬浮窗
//! - macOS / Linux 使用 Unix Domain Socket（`/tmp/filex-index-v1.sock`）支持本地全链路联调
//! - 帧格式统一采用 4 字节大端长度前缀 + UTF-8 JSON（单帧上限 32 MB）

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use filex_protocol::{IpcRequest, IpcResponse};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::watch;

const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

#[cfg(windows)]
pub const DEFAULT_ENDPOINT: &str = r"\\.\pipe\filex-index-v1";

#[cfg(not(windows))]
pub const DEFAULT_ENDPOINT: &str = "/tmp/filex-index-v1.sock";

/// 获取当前生效的 IPC 端点（支持通过环境变量 `FILEX_IPC_ENDPOINT` 覆盖）
pub fn resolve_endpoint(explicit: Option<&str>) -> String {
    if let Some(ep) = explicit.map(str::trim).filter(|s| !s.is_empty()) {
        return ep.to_string();
    }
    if let Ok(env_ep) = std::env::var("FILEX_IPC_ENDPOINT") {
        if !env_ep.trim().is_empty() {
            return env_ep;
        }
    }
    DEFAULT_ENDPOINT.to_string()
}

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("后台索引服务不可用: {0}")]
    Unavailable(String),
    #[error("IPC 通信 IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("IPC JSON 编解码失败: {0}")]
    Codec(#[from] serde_json::Error),
    #[error("IPC 帧体大小超限 ({0} 字节)")]
    FrameTooLarge(usize),
    #[error("IPC 请求超时")]
    Timeout,
}

async fn write_frame<W, T>(writer: &mut W, payload: &T) -> Result<(), IpcError>
where
    W: AsyncWrite + Unpin,
    T: serde::Serialize,
{
    let body = serde_json::to_vec(payload)?;
    if body.len() > MAX_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge(body.len()));
    }
    let len_prefix = (body.len() as u32).to_be_bytes();
    writer.write_all(&len_prefix).await?;
    writer.write_all(&body).await?;
    writer.flush().await?;
    Ok(())
}

async fn read_frame<R, T>(reader: &mut R) -> Result<Option<T>, IpcError>
where
    R: AsyncRead + Unpin,
    T: serde::de::DeserializeOwned,
{
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(err) if err.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(err) => return Err(IpcError::Io(err)),
    }

    let len = u32::from_be_bytes(len_buf) as usize;
    if len == 0 || len > MAX_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge(len));
    }

    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await?;
    let parsed = serde_json::from_slice(&body)?;
    Ok(Some(parsed))
}

async fn handle_connection<S, F, Fut>(mut stream: S, handler: Arc<F>)
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: Fn(IpcRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = IpcResponse> + Send,
{
    loop {
        match read_frame::<_, IpcRequest>(&mut stream).await {
            Ok(Some(req)) => {
                let resp = handler(req).await;
                if let Err(err) = write_frame(&mut stream, &resp).await {
                    tracing::debug!("写回 IPC 响应失败: {err}");
                    break;
                }
            }
            Ok(None) => break,
            Err(err) => {
                tracing::debug!("读取 IPC 请求结束或出错: {err}");
                break;
            }
        }
    }
}

/// 启动跨平台本地 IPC 服务端，响应 `shutdown_rx` 优雅退出
pub async fn serve_ipc<F, Fut>(
    endpoint: &str,
    handler: Arc<F>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<(), IpcError>
where
    F: Fn(IpcRequest) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = IpcResponse> + Send + 'static,
{
    #[cfg(unix)]
    {
        use tokio::net::UnixListener;

        let path = std::path::Path::new(endpoint);
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
        let listener = UnixListener::bind(path)?;
        tracing::info!("FileX IPC (Unix Socket) 正在监听: {}", endpoint);

        loop {
            tokio::select! {
                _ = shutdown_rx.changed() => {
                    if *shutdown_rx.borrow() {
                        break;
                    }
                }
                accept_res = listener.accept() => {
                    match accept_res {
                        Ok((stream, _)) => {
                            let h = Arc::clone(&handler);
                            tokio::spawn(async move {
                                handle_connection(stream, h).await;
                            });
                        }
                        Err(err) => {
                            tracing::warn!("接受 Unix Socket 连接失败: {err}");
                        }
                    }
                }
            }
        }

        let _ = std::fs::remove_file(path);
        Ok(())
    }

    #[cfg(windows)]
    {
        // 预建 4 个并发监听管道实例，彻底消除前端 Promise.all 并发请求命中单实例窗口期的 ERROR_PIPE_BUSY 抖动
        const ACCEPTOR_POOL_SIZE: usize = 4;

        let first_server = create_local_pipe_server(endpoint, true)?;
        let mut servers = Vec::with_capacity(ACCEPTOR_POOL_SIZE);
        servers.push(first_server);
        for _ in 1..ACCEPTOR_POOL_SIZE {
            match create_local_pipe_server(endpoint, false) {
                Ok(srv) => servers.push(srv),
                Err(err) => {
                    tracing::warn!("预建额外 Named Pipe 监听实例失败（将以降级实例数运行）: {err}");
                    break;
                }
            }
        }
        tracing::info!(
            "FileX IPC (Named Pipe) 正在监听: {}（并发监听池 {} 实例）",
            endpoint,
            servers.len()
        );

        let mut join_handles = Vec::with_capacity(servers.len());
        for mut server in servers {
            let ep = endpoint.to_string();
            let h = Arc::clone(&handler);
            let mut rx = shutdown_rx.clone();
            join_handles.push(tokio::spawn(async move {
                loop {
                    if *rx.borrow() {
                        break;
                    }
                    tokio::select! {
                        changed = rx.changed() => {
                            if changed.is_err() || *rx.borrow() {
                                break;
                            }
                        }
                        connect_res = server.connect() => {
                            match connect_res {
                                Ok(()) => {
                                    let connected = server;
                                    let conn_handler = Arc::clone(&h);
                                    tokio::spawn(async move {
                                        handle_connection(connected, conn_handler).await;
                                    });
                                    // 立即补充新监听实例；若短暂创建失败则退避重试，绝不让监听协程退出
                                    loop {
                                        if *rx.borrow() {
                                            return;
                                        }
                                        match create_local_pipe_server(&ep, false) {
                                            Ok(next) => {
                                                server = next;
                                                break;
                                            }
                                            Err(err) => {
                                                tracing::warn!("重建 Named Pipe 监听实例失败，50ms 后重试: {err}");
                                                tokio::select! {
                                                    changed = rx.changed() => {
                                                        if changed.is_err() || *rx.borrow() {
                                                            return;
                                                        }
                                                    }
                                                    _ = tokio::time::sleep(Duration::from_millis(50)) => {}
                                                }
                                            }
                                        }
                                    }
                                }
                                Err(err) => {
                                    tracing::warn!("接受 Named Pipe 连接失败: {err}");
                                    tokio::time::sleep(Duration::from_millis(20)).await;
                                }
                            }
                        }
                    }
                }
            }));
        }

        // 等待退出信号，再结束全部监听协程
        loop {
            if *shutdown_rx.borrow() {
                break;
            }
            if shutdown_rx.changed().await.is_err() {
                break;
            }
        }
        for jh in join_handles {
            let _ = jh.await;
        }
        Ok(())
    }
}

#[cfg(windows)]
fn create_local_pipe_server(
    endpoint: &str,
    first_instance: bool,
) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use tokio::net::windows::named_pipe::ServerOptions;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, BOOL, HLOCAL};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};

    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first_instance)
        .reject_remote_clients(true);

    // 授予 LocalSystem (SY)、Administrators (BA) 完全控制，并允许本机已认证普通用户 (AU) 读写管道，
    // 防止 LocalSystem 权限后台服务创建的 Named Pipe 拒绝普通权限桌面端连接 (Access Denied)。
    let sddl: Vec<u16> = OsStr::new("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;AU)")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
    };

    if converted.is_ok() && !sd.0.is_null() {
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: BOOL(0),
        };
        let pipe_res = unsafe {
            opts.create_with_security_attributes_raw(
                endpoint,
                (&mut sa as *mut SECURITY_ATTRIBUTES).cast(),
            )
        };
        unsafe {
            let _ = LocalFree(HLOCAL(sd.0));
        }
        return pipe_res;
    }

    opts.create(endpoint)
}

/// 轻量跨进程 IPC 客户端（面向 Desktop UI 与 CLI）
#[derive(Debug, Clone)]
pub struct IpcClient {
    endpoint: String,
    io_timeout: Duration,
}

impl IpcClient {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            io_timeout: Duration::from_secs(10),
        }
    }

    pub fn default_endpoint() -> Self {
        Self::new(resolve_endpoint(None))
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    pub async fn request(&self, req: &IpcRequest) -> Result<IpcResponse, IpcError> {
        let timeout = match req {
            IpcRequest::Reindex { .. } => Duration::from_secs(90),
            _ => self.io_timeout,
        };
        tokio::time::timeout(timeout, self.request_with_retry(req))
            .await
            .map_err(|_| IpcError::Timeout)?
    }

    async fn request_with_retry(&self, req: &IpcRequest) -> Result<IpcResponse, IpcError> {
        match self.request_inner(req).await {
            Ok(resp) => Ok(resp),
            Err(err) if is_transient_ipc_error(&err) => {
                tokio::time::sleep(Duration::from_millis(20)).await;
                self.request_inner(req).await
            }
            Err(err) => Err(err),
        }
    }

    async fn request_inner(&self, req: &IpcRequest) -> Result<IpcResponse, IpcError> {
        #[cfg(unix)]
        {
            use tokio::net::UnixStream;

            let mut stream = UnixStream::connect(&self.endpoint)
                .await
                .map_err(|e| IpcError::Unavailable(e.to_string()))?;
            write_frame(&mut stream, req).await?;
            read_frame::<_, IpcResponse>(&mut stream)
                .await?
                .ok_or_else(|| IpcError::Unavailable("服务端提前关闭连接".into()))
        }

        #[cfg(windows)]
        {
            use tokio::net::windows::named_pipe::ClientOptions;

            // Windows Named Pipe 在高并发打开时可能短暂返回 ERROR_PIPE_BUSY (231)，
            // 按官方最佳实践短退避重试；若服务未启动 (ERROR_FILE_NOT_FOUND = 2) 则立即失败不等待。
            const ERROR_PIPE_BUSY: i32 = 231;
            let mut backoff_ms = 5u64;
            let mut attempts = 0u32;

            let mut client = loop {
                match ClientOptions::new().open(&self.endpoint) {
                    Ok(c) => break c,
                    Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY) && attempts < 45 => {
                        attempts += 1;
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                        backoff_ms = (backoff_ms + 5).min(40);
                    }
                    Err(e) => return Err(IpcError::Unavailable(e.to_string())),
                }
            };

            write_frame(&mut client, req).await?;
            read_frame::<_, IpcResponse>(&mut client)
                .await?
                .ok_or_else(|| IpcError::Unavailable("服务端提前关闭连接".into()))
        }
    }
}

fn is_transient_ipc_error(err: &IpcError) -> bool {
    match err {
        IpcError::Io(io_err) => matches!(
            io_err.kind(),
            std::io::ErrorKind::BrokenPipe
                | std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::UnexpectedEof
                | std::io::ErrorKind::Interrupted
                | std::io::ErrorKind::WouldBlock
        ),
        IpcError::Unavailable(msg) => {
            msg.contains("提前关闭") || msg.contains("231") || msg.to_ascii_lowercase().contains("busy")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip_framed_protocol_over_duplex_keepalive() {
        let (mut client_stream, server_stream) = tokio::io::duplex(64 * 1024);
        let handler = Arc::new(|req: IpcRequest| async move {
            match req {
                IpcRequest::Ping => IpcResponse::Pong {
                    version: "0.2.0-test".into(),
                },
                IpcRequest::GetWatcherStatus => {
                    IpcResponse::WatcherStatus(filex_protocol::WatcherStatus {
                        active: true,
                        backend: "usn-journal".into(),
                        watched_roots: vec![r"C:\".into()],
                        events_applied: 7,
                        last_event_unix_ms: Some(1_735_689_600_000),
                    })
                }
                _ => IpcResponse::Error {
                    message: "unsupported".into(),
                },
            }
        });

        let srv = tokio::spawn(handle_connection(server_stream, handler));

        // 同一连接上连续发送多帧，验证长度前缀分帧与 Keep-Alive 复用
        write_frame(&mut client_stream, &IpcRequest::Ping)
            .await
            .unwrap();
        let resp1: IpcResponse = read_frame(&mut client_stream).await.unwrap().unwrap();
        match resp1 {
            IpcResponse::Pong { version } => assert_eq!(version, "0.2.0-test"),
            other => panic!("unexpected response: {other:?}"),
        }

        write_frame(&mut client_stream, &IpcRequest::GetWatcherStatus)
            .await
            .unwrap();
        let resp2: IpcResponse = read_frame(&mut client_stream).await.unwrap().unwrap();
        match resp2 {
            IpcResponse::WatcherStatus(ws) => {
                assert!(ws.active);
                assert_eq!(ws.backend, "usn-journal");
                assert_eq!(ws.events_applied, 7);
            }
            other => panic!("unexpected response: {other:?}"),
        }

        drop(client_stream);
        srv.await.unwrap();
    }

    #[tokio::test]
    async fn rejects_oversized_frame_header() {
        let (mut writer, mut reader) = tokio::io::duplex(64);
        let oversized_len = ((MAX_FRAME_BYTES + 1) as u32).to_be_bytes();
        writer.write_all(&oversized_len).await.unwrap();
        let err = read_frame::<_, IpcRequest>(&mut reader).await.unwrap_err();
        assert!(matches!(err, IpcError::FrameTooLarge(_)));
    }

    #[tokio::test]
    async fn roundtrip_ipc_socket_transport_when_permitted() {
        #[cfg(unix)]
        let endpoint = format!(
            "/tmp/filex-ipc-test-{}-{}.sock",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        #[cfg(windows)]
        let endpoint = format!(r"\\.\pipe\filex-ipc-test-{}", std::process::id());

        let (tx, rx) = watch::channel(false);
        let ep_srv = endpoint.clone();
        let server_task = tokio::spawn(async move {
            let handler = Arc::new(|req: IpcRequest| async move {
                match req {
                    IpcRequest::Ping => IpcResponse::Pong {
                        version: "0.2.0-live".into(),
                    },
                    _ => IpcResponse::Error {
                        message: "unsupported".into(),
                    },
                }
            });
            serve_ipc(&ep_srv, handler, rx).await
        });

        tokio::time::sleep(Duration::from_millis(40)).await;

        let client = IpcClient::new(&endpoint);
        match client.request(&IpcRequest::Ping).await {
            Ok(IpcResponse::Pong { version }) => assert_eq!(version, "0.2.0-live"),
            Ok(other) => panic!("unexpected response: {other:?}"),
            Err(IpcError::Unavailable(msg)) if msg.contains("Operation not permitted") => {
                // 受限沙盒禁止本地 socket bind/connect 时跳过传输层绑定测试
            }
            Err(err) => panic!("unexpected ipc error: {err:?}"),
        }

        let _ = tx.send(true);
        let _ = server_task.await;
    }

    #[tokio::test]
    async fn handles_concurrent_burst_requests_without_disconnect() {
        #[cfg(unix)]
        let endpoint = format!(
            "/tmp/filex-ipc-burst-{}-{}.sock",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        #[cfg(windows)]
        let endpoint = format!(r"\\.\pipe\filex-ipc-burst-{}", std::process::id());

        let (tx, rx) = watch::channel(false);
        let ep_srv = endpoint.clone();
        let server_task = tokio::spawn(async move {
            let handler = Arc::new(|req: IpcRequest| async move {
                match req {
                    IpcRequest::Ping => IpcResponse::Pong {
                        version: "0.1.5-burst".into(),
                    },
                    IpcRequest::GetWatcherStatus => {
                        IpcResponse::WatcherStatus(filex_protocol::WatcherStatus {
                            active: true,
                            backend: "usn-journal".into(),
                            watched_roots: vec![r"C:\".into()],
                            events_applied: 42,
                            last_event_unix_ms: None,
                        })
                    }
                    _ => IpcResponse::Error {
                        message: "unsupported".into(),
                    },
                }
            });
            serve_ipc(&ep_srv, handler, rx).await
        });

        tokio::time::sleep(Duration::from_millis(50)).await;

        let client = IpcClient::new(&endpoint);
        if let Err(IpcError::Unavailable(msg)) = client.request(&IpcRequest::Ping).await {
            if msg.contains("Operation not permitted") {
                let _ = tx.send(true);
                let _ = server_task.await;
                return;
            }
            panic!("initial probe failed: {msg}");
        }

        // 并发模拟设置页 + 搜索框同时发出 16 个 IPC 请求，验证 Named Pipe 零 ERROR_PIPE_BUSY 断开
        let mut tasks = Vec::new();
        for idx in 0..16 {
            let c = client.clone();
            tasks.push(tokio::spawn(async move {
                let req = if idx % 2 == 0 {
                    IpcRequest::Ping
                } else {
                    IpcRequest::GetWatcherStatus
                };
                c.request(&req).await
            }));
        }

        for task in tasks {
            let resp = task.await.unwrap().expect("concurrent IPC request failed");
            assert!(matches!(
                resp,
                IpcResponse::Pong { .. } | IpcResponse::WatcherStatus(_)
            ));
        }

        let _ = tx.send(true);
        let _ = server_task.await;
    }
}
