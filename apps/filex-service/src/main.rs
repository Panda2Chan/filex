//! FileX 后台常驻索引守护服务
//!
//! 能力矩阵：
//! - 前台守护运行：`filex-service run --root <dir>`
//! - Windows SCM 托管服务：`filex-service install` / `uninstall` / `service`（免 UAC 弹窗）
//! - 实时增量监听：后台定期拉取 Windows `USN Journal`（或非 NTFS 增量核对）并 `O(depth)` 更新文件夹体积
//! - 跨进程 IPC：Windows Named Pipe（`\\.\pipe\filex-index-v1`）/ Unix Socket（`/tmp/filex-index-v1.sock`）

#[cfg(windows)]
mod win_service;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::Result;
use clap::{Parser, Subcommand};
use filex_app_analyzer::{discover_installed_apps, enrich_apps_with_size_lookup};
use filex_core_index::{
    inspect_storage, FileIndex, IncrementalWatcher, SmartScanner, VolumeScanner,
};
use filex_ipc::{resolve_endpoint, serve_ipc, IpcClient};
use filex_protocol::{format_bytes, IpcRequest, IpcResponse, WatcherStatus};
use tokio::sync::{watch, RwLock};
use tracing::{info, warn};

#[derive(Debug, Parser)]
#[command(name = "filex-service", version, about = "FileX 后台常驻索引与 USN 监听服务")]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// 前台启动常驻守护服务（适合开发联调或手动后台运行）
    Run {
        /// 要索引并持续监听的根目录（可重复传入多次，Windows 默认 C:\）
        #[arg(short, long)]
        root: Vec<PathBuf>,
        /// 自定义 IPC 端点地址（默认自动使用 Named Pipe / Unix Socket）
        #[arg(short, long)]
        endpoint: Option<String>,
    },
    /// 由 Windows Service Control Manager (SCM) 启动的服务入口
    Service {
        #[arg(short, long)]
        root: Vec<PathBuf>,
        #[arg(short, long)]
        endpoint: Option<String>,
    },
    /// 将 FileX 注册为开机自启的 LocalSystem Windows 服务（仅 Windows）
    Install {
        #[arg(short, long)]
        root: Vec<PathBuf>,
    },
    /// 停止并卸载 FileX Windows 服务（仅 Windows）
    Uninstall,
    /// 探测运行中的 FileX 后台服务状态与索引统计
    Ping {
        #[arg(short, long)]
        endpoint: Option<String>,
    },
}

pub struct ServiceEngine {
    index: RwLock<FileIndex>,
    watcher: Arc<Mutex<IncrementalWatcher>>,
    /// 缓存最新监听状态快照，让 `GetWatcherStatus` 零锁竞争微秒级返回，不被后台 USN 轮询阻塞
    watcher_status_cache: std::sync::RwLock<WatcherStatus>,
}

impl ServiceEngine {
    pub fn new(index: FileIndex, watcher: IncrementalWatcher) -> Self {
        let initial_status = watcher.status();
        Self {
            index: RwLock::new(index),
            watcher: Arc::new(Mutex::new(watcher)),
            watcher_status_cache: std::sync::RwLock::new(initial_status),
        }
    }

    pub fn watcher_status(&self) -> WatcherStatus {
        self.watcher_status_cache
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// 在阻塞线程池中拉取一次底层监听器（不卡住 Tokio IPC 异步线程），再批量应用到内存索引树
    pub async fn sync_incremental_changes(&self) -> usize {
        let watcher_arc = Arc::clone(&self.watcher);
        let poll_res = tokio::task::spawn_blocking(move || {
            let mut guard = watcher_arc.lock().ok()?;
            let events = guard.poll_changes();
            let status = guard.status();
            Some((events, status))
        })
        .await;

        let Some((events, latest_status)) = poll_res.ok().flatten() else {
            return 0;
        };
        if let Ok(mut cache) = self.watcher_status_cache.write() {
            *cache = latest_status;
        }
        if events.is_empty() {
            return 0;
        }
        let count = events.len();
        let mut guard = self.index.write().await;
        for ev in events {
            guard.apply_change(ev);
        }
        count
    }

    pub async fn handle_request(&self, req: IpcRequest) -> IpcResponse {
        match req {
            IpcRequest::Ping => IpcResponse::Pong {
                version: env!("CARGO_PKG_VERSION").to_string(),
            },
            IpcRequest::GetStats => {
                let guard = self.index.read().await;
                IpcResponse::Stats(guard.stats())
            }
            IpcRequest::GetWatcherStatus => IpcResponse::WatcherStatus(self.watcher_status()),
            IpcRequest::Search(query) => {
                let guard = self.index.read().await;
                IpcResponse::Search(guard.search(&query))
            }
            IpcRequest::InspectStorage { path, limit } => {
                let guard = self.index.read().await;
                IpcResponse::Storage(inspect_storage(&guard, path.as_deref(), limit))
            }
            IpcRequest::Reindex { roots } => {
                let paths: Vec<PathBuf> = if roots.is_empty() {
                    default_service_roots()
                } else {
                    roots.into_iter().map(PathBuf::from).collect()
                };
                let watch_paths = paths.clone();

                match tokio::task::spawn_blocking(move || {
                    let index = SmartScanner.scan_roots(&paths)?;
                    let watcher = IncrementalWatcher::new(watch_paths);
                    Ok::<_, filex_core_index::IndexError>((index, watcher))
                })
                .await
                {
                    Ok(Ok((new_index, new_watcher))) => {
                        let stats = new_index.stats();
                        let new_status = new_watcher.status();
                        *self.index.write().await = new_index;
                        if let Ok(mut w) = self.watcher.lock() {
                            *w = new_watcher;
                        }
                        if let Ok(mut cache) = self.watcher_status_cache.write() {
                            *cache = new_status;
                        }
                        IpcResponse::Stats(stats)
                    }
                    Ok(Err(err)) => IpcResponse::Error {
                        message: err.to_string(),
                    },
                    Err(err) => IpcResponse::Error {
                        message: format!("后台重建索引任务异常: {err}"),
                    },
                }
            }
            IpcRequest::ListApps { query } => {
                let mut apps = tokio::task::spawn_blocking(move || {
                    discover_installed_apps(query.as_deref())
                })
                .await
                .unwrap_or_default();
                let guard = self.index.read().await;
                enrich_apps_with_size_lookup(&mut apps, |dir| {
                    guard.get_by_path(dir).map(|n| n.effective_size())
                });
                IpcResponse::Apps { apps }
            }
        }
    }
}

pub async fn run_daemon(
    roots: Vec<PathBuf>,
    endpoint: String,
    shutdown_rx: watch::Receiver<bool>,
) -> Result<()> {
    let target_roots = if roots.is_empty() {
        default_service_roots()
    } else {
        roots
    };

    info!(
        "FileX Service 启动，初始扫描根目录: {:?}",
        target_roots
    );

    let scan_roots = target_roots.clone();
    let (index, watcher) = tokio::task::spawn_blocking(move || {
        let idx = SmartScanner.scan_roots(&scan_roots)?;
        let watcher = IncrementalWatcher::new(scan_roots);
        Ok::<_, filex_core_index::IndexError>((idx, watcher))
    })
    .await??;

    let stats = index.stats();
    let w_status = watcher.status();
    info!(
        "初始索引就绪: {} 项（{}），耗时 {} ms，扫描后端 {}，监听后端 {}",
        stats.total_entries,
        format_bytes(stats.total_size),
        stats.scan_duration_ms,
        stats.scanner_backend,
        w_status.backend
    );

    let engine = Arc::new(ServiceEngine::new(index, watcher));

    // 启动后台实时增量同步任务（Windows 下直接拉取 USN Journal，非 NTFS 下定期核对增量）
    let engine_watch = Arc::clone(&engine);
    let mut watch_shutdown = shutdown_rx.clone();
    let watcher_task = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(1200));
        loop {
            tokio::select! {
                _ = watch_shutdown.changed() => {
                    if *watch_shutdown.borrow() {
                        break;
                    }
                }
                _ = interval.tick() => {
                    let applied = engine_watch.sync_incremental_changes().await;
                    if applied > 0 {
                        info!("实时增量监听器已同步 {} 条变更并更新目录体积", applied);
                    }
                }
            }
        }
    });

    let engine_ipc = Arc::clone(&engine);
    let handler = Arc::new(move |req: IpcRequest| {
        let eng = Arc::clone(&engine_ipc);
        async move { eng.handle_request(req).await }
    });

    let ipc_res = serve_ipc(&endpoint, handler, shutdown_rx.clone()).await;
    let _ = shutdown_rx.borrow();
    watcher_task.abort();
    ipc_res?;
    info!("FileX Service 已安全停止");
    Ok(())
}

fn default_service_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut volumes: Vec<PathBuf> = filex_core_index::list_disk_volumes()
            .into_iter()
            .map(|d| PathBuf::from(d.mount_point))
            .filter(|p| p.exists())
            .collect();
        if volumes.is_empty() {
            volumes.push(PathBuf::from(r"C:\"));
        }
        volumes
    }
    #[cfg(not(windows))]
    {
        vec![std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))]
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter("info")
        .compact()
        .init();

    let cli = Cli::parse();
    let cmd = cli.command.unwrap_or(Commands::Run {
        root: Vec::new(),
        endpoint: None,
    });

    match cmd {
        Commands::Run { root, endpoint } => {
            let ep = resolve_endpoint(endpoint.as_deref());
            let (tx, rx) = watch::channel(false);
            tokio::spawn(async move {
                if tokio::signal::ctrl_c().await.is_ok() {
                    info!("收到停止信号 (Ctrl+C)，准备优雅退出...");
                    let _ = tx.send(true);
                }
            });
            run_daemon(root, ep, rx).await?;
        }
        Commands::Service { root, endpoint } => {
            #[cfg(windows)]
            {
                let ep = resolve_endpoint(endpoint.as_deref());
                win_service::run_as_windows_service(root, ep)?;
            }
            #[cfg(not(windows))]
            {
                let _ = (root, endpoint);
                warn!("Windows SCM 服务模式仅在 Windows 平台可用，请使用 `filex-service run` 前台启动");
            }
        }
        Commands::Install { root } => {
            #[cfg(windows)]
            {
                // 未显式传 --root 时不写死静态盘符，由服务启动时动态发现全部本地磁盘
                win_service::install_windows_service(&root)?;
            }
            #[cfg(not(windows))]
            {
                let _ = root;
                warn!("`install` 子命令仅用于注册 Windows Service");
            }
        }
        Commands::Uninstall => {
            #[cfg(windows)]
            {
                win_service::uninstall_windows_service()?;
            }
            #[cfg(not(windows))]
            {
                warn!("`uninstall` 子命令仅用于卸载 Windows Service");
            }
        }
        Commands::Ping { endpoint } => {
            let ep = resolve_endpoint(endpoint.as_deref());
            let client = IpcClient::new(&ep);
            let pong = client.request(&IpcRequest::Ping).await?;
            let stats = client.request(&IpcRequest::GetStats).await?;
            let watcher = client.request(&IpcRequest::GetWatcherStatus).await?;
            println!("IPC 端点 : {ep}");
            println!("Ping     : {}", serde_json::to_string(&pong)?);
            println!("索引状态 : {}", serde_json::to_string(&stats)?);
            println!("监听状态 : {}", serde_json::to_string(&watcher)?);
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use filex_protocol::{SearchQuery, SortBy};

    #[tokio::test]
    async fn service_engine_syncs_live_file_add_resize_and_delete() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "filex-svc-e2e-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let initial_file = tmp_dir.join("seed.bin");
        std::fs::write(&initial_file, vec![1u8; 2048]).unwrap();

        let index = SmartScanner.scan_roots(&[tmp_dir.clone()]).unwrap();
        let watcher = IncrementalWatcher::new(vec![tmp_dir.clone()]);
        let engine = ServiceEngine::new(index, watcher);

        // 1. 校验初始聚合体积 = 2048
        match engine.handle_request(IpcRequest::GetStats).await {
            IpcResponse::Stats(s) => assert_eq!(s.total_size, 2048),
            other => panic!("unexpected stats: {other:?}"),
        }

        // 2. 新增一个 4096 字节的文件，并等待实时增量监听器同步（兼容异步 FSEvents / USN）
        let added = tmp_dir.join("live_added.dat");
        std::fs::write(&added, vec![2u8; 4096]).unwrap();
        let mut added_synced = false;
        for _ in 0..40 {
            let applied = engine.sync_incremental_changes().await;
            if applied > 0 {
                if let IpcResponse::Stats(s) = engine.handle_request(IpcRequest::GetStats).await {
                    if s.total_size == 6144 {
                        added_synced = true;
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        assert!(added_synced, "新增文件未能在预期时间内完成增量同步");

        // 3. 通过 IPC Search 验证无需全量重扫就能立刻搜到新文件且根目录体积已变为 6144
        match engine
            .handle_request(IpcRequest::Search(SearchQuery {
                raw: "live_added".into(),
                limit: 10,
                sort_by: SortBy::Relevance,
            }))
            .await
        {
            IpcResponse::Search(resp) => {
                assert_eq!(resp.hits.len(), 1);
                assert_eq!(resp.hits[0].size, 4096);
            }
            other => panic!("unexpected search: {other:?}"),
        }
        match engine.handle_request(IpcRequest::GetStats).await {
            IpcResponse::Stats(s) => assert_eq!(s.total_size, 6144),
            other => panic!("unexpected stats after add: {other:?}"),
        }

        // 4. 删除新增文件并增量同步，根目录体积回到 2048
        std::fs::remove_file(&added).unwrap();
        let mut removed_synced = false;
        for _ in 0..40 {
            let applied = engine.sync_incremental_changes().await;
            if applied > 0 {
                if let IpcResponse::Stats(s) = engine.handle_request(IpcRequest::GetStats).await {
                    if s.total_size == 2048 {
                        removed_synced = true;
                        break;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        assert!(removed_synced, "删除文件未能在预期时间内完成增量同步");
        match engine.handle_request(IpcRequest::GetStats).await {
            IpcResponse::Stats(s) => assert_eq!(s.total_size, 2048),
            other => panic!("unexpected stats after delete: {other:?}"),
        }

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
