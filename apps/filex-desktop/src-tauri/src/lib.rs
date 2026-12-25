mod preview;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};

use filex_app_analyzer::{
    discover_installed_apps, enrich_apps_with_size_lookup, scan_app_residuals,
};
use filex_core_index::{
    analyze_space_killers, inspect_storage, FileIndex, FrecencyStore, SmartScanner, VolumeScanner,
};
use filex_extensions::{CommandContext, ExtensionRegistry};
use filex_ipc::IpcClient;
use filex_protocol::{
    AppKeyFile, CommandItem, FilePreview, IndexStats, InstalledApp, IpcRequest, IpcResponse,
    SearchQuery, SearchResponse, SpaceKillersReport, StorageOverview, WatcherStatus,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tracing::{info, warn};

/// 前端状态栏展示的运行模式与悬浮窗行为状态
#[derive(Debug, Clone, Serialize)]
struct RuntimeStatus {
    /// `service-ipc` 表示正在直连后台 `filex-service`；`embedded` 表示使用内置索引
    mode: String,
    ipc_endpoint: String,
    service_connected: bool,
    watcher: WatcherStatus,
    pinned: bool,
    auto_hide_on_blur: bool,
    /// 当前实际注册生效的全局唤起热键展示文本（若全部冲突则为 None）
    active_shortcut: Option<String>,
}

/// 桌面宿主内存状态：优先转发至常驻 `filex-service`，服务未运行时自动无缝回退内置索引
struct AppState {
    ipc_client: IpcClient,
    service_connected: AtomicBool,
    pinned: AtomicBool,
    auto_hide_on_blur: AtomicBool,
    /// 记录最近一次弹出窗口的时间戳（毫秒），用于防抖避免刚唤起瞬间误触发失焦隐藏
    last_shown_ms: AtomicU64,
    active_shortcut: RwLock<Option<String>>,
    extensions: ExtensionRegistry,
    frecency: RwLock<FrecencyStore>,
    index: RwLock<FileIndex>,
    apps: RwLock<Vec<InstalledApp>>,
}

impl AppState {
    fn new() -> Self {
        let frecency = FrecencyStore::default_storage_path()
            .map(|p| FrecencyStore::load_from_file(&p))
            .unwrap_or_default();
        Self {
            ipc_client: IpcClient::default_endpoint(),
            service_connected: AtomicBool::new(false),
            pinned: AtomicBool::new(false),
            auto_hide_on_blur: AtomicBool::new(true),
            last_shown_ms: AtomicU64::new(now_ms()),
            active_shortcut: RwLock::new(None),
            extensions: ExtensionRegistry::with_builtins(),
            frecency: RwLock::new(frecency),
            index: RwLock::new(FileIndex::default()),
            apps: RwLock::new(Vec::new()),
        }
    }

    async fn try_ipc(&self, req: IpcRequest) -> Option<IpcResponse> {
        match self.ipc_client.request(&req).await {
            Ok(resp) => {
                self.service_connected.store(true, Ordering::Relaxed);
                Some(resp)
            }
            Err(_) => {
                self.service_connected.store(false, Ordering::Relaxed);
                None
            }
        }
    }
}

#[tauri::command]
async fn get_runtime_status(state: State<'_, AppState>) -> Result<RuntimeStatus, String> {
    let watcher = match state.try_ipc(IpcRequest::GetWatcherStatus).await {
        Some(IpcResponse::WatcherStatus(ws)) => ws,
        _ => WatcherStatus {
            active: false,
            backend: "embedded-static".into(),
            watched_roots: state
                .index
                .read()
                .map(|g| g.stats().roots)
                .unwrap_or_default(),
            events_applied: 0,
            last_event_unix_ms: None,
        },
    };

    let connected = state.service_connected.load(Ordering::Relaxed);
    let active_shortcut = state.active_shortcut.read().ok().and_then(|g| g.clone());
    Ok(RuntimeStatus {
        mode: if connected {
            "service-ipc".into()
        } else {
            "embedded".into()
        },
        ipc_endpoint: state.ipc_client.endpoint().to_string(),
        service_connected: connected,
        watcher,
        pinned: state.pinned.load(Ordering::Relaxed),
        auto_hide_on_blur: state.auto_hide_on_blur.load(Ordering::Relaxed),
        active_shortcut,
    })
}

#[tauri::command]
fn set_global_shortcut(
    preset: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<String, String> {
    let (shortcut, label) = parse_shortcut_preset(&preset)
        .ok_or_else(|| format!("不支持的快捷键预设: {preset}"))?;

    let _ = app.global_shortcut().unregister_all();
    app.global_shortcut()
        .register(shortcut)
        .map_err(|e| format!("快捷键 {label} 注册失败（可能已被系统或其他应用占用）: {e}"))?;

    if let Ok(mut guard) = state.active_shortcut.write() {
        *guard = Some(label.to_string());
    }
    info!("已切换全局唤起快捷键: {label}");
    Ok(label.to_string())
}

#[tauri::command]
async fn reconnect_service(state: State<'_, AppState>) -> Result<RuntimeStatus, String> {
    let _ = state.try_ipc(IpcRequest::Ping).await;
    get_runtime_status(state).await
}

#[tauri::command]
fn set_window_pin(
    pinned: bool,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    state.pinned.store(pinned, Ordering::Relaxed);
    if let Some(window) = app.get_webview_window("main") {
        window
            .set_always_on_top(pinned)
            .map_err(|e| e.to_string())?;
    }
    Ok(pinned)
}

#[tauri::command]
async fn get_index_stats(state: State<'_, AppState>) -> Result<IndexStats, String> {
    if let Some(IpcResponse::Stats(stats)) = state.try_ipc(IpcRequest::GetStats).await {
        return Ok(stats);
    }
    let guard = state.index.read().map_err(|e| e.to_string())?;
    Ok(guard.stats())
}

#[tauri::command]
async fn search_entries(
    query: SearchQuery,
    state: State<'_, AppState>,
) -> Result<SearchResponse, String> {
    if let Some(IpcResponse::Search(mut resp)) =
        state.try_ipc(IpcRequest::Search(query.clone())).await
    {
        // IPC 模式在桌面侧叠加本地 Frecency 偏好重排（相关度排序时生效）
        if query.sort_by == filex_protocol::SortBy::Relevance {
            if let Ok(frec) = state.frecency.read() {
                if !frec.is_empty() {
                    let q_lower = query.raw.trim().to_lowercase();
                    for hit in &mut resp.hits {
                        hit.score = hit
                            .score
                            .saturating_add(frec.score_boost(&hit.path, &q_lower));
                    }
                    resp.hits.sort_by(|a, b| b.score.cmp(&a.score));
                }
            }
        }
        return Ok(resp);
    }
    let guard = state.index.read().map_err(|e| e.to_string())?;
    let frec = state.frecency.read().ok();
    Ok(guard.search_with_frecency(&query, frec.as_deref()))
}

#[tauri::command]
fn record_open_usage(
    key: String,
    query: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let snapshot = {
        let mut guard = state.frecency.write().map_err(|e| e.to_string())?;
        guard.record_open(&key, query.as_deref());
        guard.clone()
    };
    if let Some(path) = FrecencyStore::default_storage_path() {
        let _ = snapshot.save_to_file(&path);
    }
    Ok(())
}

#[tauri::command]
async fn preview_file(path: String) -> Result<FilePreview, String> {
    tauri::async_runtime::spawn_blocking(move || preview::build_file_preview(Path::new(&path)))
        .await
        .map_err(|e| format!("预览任务执行失败: {e}"))?
}

#[tauri::command]
async fn get_space_killers(
    min_dup_mb: Option<u64>,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<SpaceKillersReport, String> {
    let min_bytes = min_dup_mb.unwrap_or(1).max(1) * 1024 * 1024;
    let max_items = limit.unwrap_or(25);
    let index_clone = state.index.read().map_err(|e| e.to_string())?.clone();
    tauri::async_runtime::spawn_blocking(move || {
        analyze_space_killers(&index_clone, min_bytes, max_items)
    })
    .await
    .map_err(|e| format!("空间杀手分析失败: {e}"))
}

#[tauri::command]
async fn scan_residuals(
    app_name: String,
    publisher: Option<String>,
    install_location: Option<String>,
) -> Result<Vec<AppKeyFile>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        scan_app_residuals(
            &app_name,
            publisher.as_deref(),
            install_location.as_deref(),
        )
    })
    .await
    .map_err(|e| format!("扫描残留目录失败: {e}"))
}

#[tauri::command]
async fn move_to_trash(path: String, state: State<'_, AppState>) -> Result<(), String> {
    let target = PathBuf::from(&path);
    let target_for_trash = target.clone();
    tauri::async_runtime::spawn_blocking(move || preview::move_to_system_trash(&target_for_trash))
        .await
        .map_err(|e| format!("回收站任务执行失败: {e}"))??;

    // 从内存索引同步移除已移至回收站的节点，目录总大小即时更新
    if let Ok(mut guard) = state.index.write() {
        guard.remove_path(&target);
    }
    Ok(())
}

#[tauri::command]
fn open_system_apps_settings() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", "ms-settings:appsfeatures"])
            .spawn()
            .map_err(|e| format!("打开 Windows 应用设置失败: {e}"))?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg("/Applications")
            .spawn()
            .map_err(|e| format!("打开应用程序目录失败: {e}"))?;
        Ok(())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        Err("当前系统不支持此快捷入口".into())
    }
}

#[tauri::command]
async fn get_storage_overview(
    path: Option<String>,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<StorageOverview, String> {
    let resolved_limit = limit.unwrap_or(60);
    if let Some(IpcResponse::Storage(overview)) = state
        .try_ipc(IpcRequest::InspectStorage {
            path: path.clone(),
            limit: resolved_limit,
        })
        .await
    {
        return Ok(overview);
    }
    let guard = state.index.read().map_err(|e| e.to_string())?;
    Ok(inspect_storage(&guard, path.as_deref(), resolved_limit))
}

/// 持久化在用户配置目录的索引范围设置
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct UserSettings {
    indexed_roots: Vec<String>,
}

/// 推荐的一键勾选索引目录
#[derive(Debug, Clone, Serialize)]
struct SuggestedRoot {
    label: String,
    path: String,
}

fn settings_file_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var("APPDATA")
            .ok()
            .map(|base| PathBuf::from(base).join("FileX").join("settings.json"))
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME").ok().map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("filex")
                .join("settings.json")
        })
    }
}

fn load_saved_roots() -> Option<Vec<PathBuf>> {
    let path = settings_file_path()?;
    let raw = std::fs::read_to_string(path).ok()?;
    let settings: UserSettings = serde_json::from_str(&raw).ok()?;
    let roots: Vec<PathBuf> = settings
        .indexed_roots
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.exists())
        .collect();
    if roots.is_empty() {
        None
    } else {
        Some(roots)
    }
}

fn save_indexed_roots(roots: &[PathBuf]) {
    let Some(path) = settings_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let settings = UserSettings {
        indexed_roots: roots
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect(),
    };
    if let Ok(bytes) = serde_json::to_vec_pretty(&settings) {
        let _ = std::fs::write(path, bytes);
    }
}

#[tauri::command]
fn get_suggested_roots() -> Vec<SuggestedRoot> {
    let mut list = Vec::new();

    #[cfg(windows)]
    {
        for disk in filex_core_index::list_disk_volumes() {
            list.push(SuggestedRoot {
                label: format!("磁盘 {} ({})", disk.mount_point, disk.file_system),
                path: disk.mount_point,
            });
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(&profile);
            for (label, sub) in [
                ("下载 (Downloads)", "Downloads"),
                ("桌面 (Desktop)", "Desktop"),
                ("文档 (Documents)", "Documents"),
                ("图片 (Pictures)", "Pictures"),
            ] {
                let p = base.join(sub);
                if p.exists() {
                    list.push(SuggestedRoot {
                        label: label.into(),
                        path: p.to_string_lossy().into_owned(),
                    });
                }
            }
            list.push(SuggestedRoot {
                label: "用户主目录".into(),
                path: profile,
            });
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let base = PathBuf::from(&home);
            for (label, sub) in [
                ("下载 (Downloads)", "Downloads"),
                ("桌面 (Desktop)", "Desktop"),
                ("文稿 (Documents)", "Documents"),
                ("图片 (Pictures)", "Pictures"),
                ("影片 (Movies)", "Movies"),
                ("代码 (code)", "code"),
            ] {
                let p = base.join(sub);
                if p.exists() {
                    list.push(SuggestedRoot {
                        label: label.into(),
                        path: p.to_string_lossy().into_owned(),
                    });
                }
            }
            list.push(SuggestedRoot {
                label: "用户主目录 (~)".into(),
                path: home,
            });
        }
        let apps_dir = PathBuf::from("/Applications");
        if apps_dir.exists() {
            list.push(SuggestedRoot {
                label: "应用程序 (/Applications)".into(),
                path: "/Applications".into(),
            });
        }
    }

    list
}

#[tauri::command]
async fn reindex_paths(
    roots: Vec<String>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<IndexStats, String> {
    let target_roots: Vec<PathBuf> = if roots.is_empty() {
        default_initial_roots()
    } else {
        roots
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    };

    if !target_roots.is_empty() {
        save_indexed_roots(&target_roots);
    }

    if state.service_connected.load(Ordering::Relaxed) {
        let root_strs: Vec<String> = target_roots
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        match state
            .try_ipc(IpcRequest::Reindex { roots: root_strs })
            .await
        {
            Some(IpcResponse::Stats(stats)) => {
                let _ = app.emit("filex://index-ready", &stats);
                return Ok(stats);
            }
            Some(IpcResponse::Error { message }) => return Err(message),
            _ => {}
        }
    }

    let new_index =
        tauri::async_runtime::spawn_blocking(move || SmartScanner.scan_roots(&target_roots))
            .await
            .map_err(|e| format!("后台索引任务执行失败: {e}"))?
            .map_err(|e| e.to_string())?;

    let stats = new_index.stats();
    {
        let mut guard = state.index.write().map_err(|e| e.to_string())?;
        *guard = new_index;
    }
    let _ = app.emit("filex://index-ready", &stats);
    Ok(stats)
}

#[tauri::command]
async fn list_installed_apps(
    query: Option<String>,
    refresh: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<InstalledApp>, String> {
    if !refresh.unwrap_or(false) && state.service_connected.load(Ordering::Relaxed) {
        if let Some(IpcResponse::Apps(apps)) = state
            .try_ipc(IpcRequest::ListApps {
                query: query.clone(),
            })
            .await
        {
            return Ok(apps);
        }
    }

    let need_scan = refresh.unwrap_or(false)
        || state
            .apps
            .read()
            .map(|g| g.is_empty())
            .unwrap_or(true);

    if need_scan {
        let mut scanned = tauri::async_runtime::spawn_blocking(|| discover_installed_apps(None))
            .await
            .map_err(|e| format!("扫描已安装应用失败: {e}"))?;
        if let Ok(idx_guard) = state.index.read() {
            enrich_apps_with_size_lookup(&mut scanned, |dir| {
                idx_guard.get_by_path(dir).map(|n| n.effective_size())
            });
        }
        let mut guard = state.apps.write().map_err(|e| e.to_string())?;
        *guard = scanned;
    }

    let guard = state.apps.read().map_err(|e| e.to_string())?;
    if let Some(q) = query.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        let q_lower = q.to_lowercase();
        Ok(guard
            .iter()
            .filter(|app| {
                app.name.to_lowercase().contains(&q_lower)
                    || app
                        .publisher
                        .as_deref()
                        .map(|p| p.to_lowercase().contains(&q_lower))
                        .unwrap_or(false)
                    || app
                        .executable_path
                        .as_deref()
                        .map(|p| p.to_lowercase().contains(&q_lower))
                        .unwrap_or(false)
            })
            .cloned()
            .collect())
    } else {
        Ok(guard.clone())
    }
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err(format!("路径不存在: {path}"));
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("cmd")
            .args(["/C", "start", "", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        // 若目标是 `.app/Contents/MacOS/<bin>`，改用所属 `.app` 包路径拉起原生 GUI 应用窗口，避免弹出 Terminal
        let launch_target = filex_app_analyzer::macos_bundle_root_for_binary(Path::new(&path))
            .unwrap_or_else(|| PathBuf::from(&path));
        Command::new("open")
            .arg(&launch_target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        Command::new("xdg-open")
            .arg(&path)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

#[tauri::command]
fn reveal_in_folder(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err(format!("路径不存在: {path}"));
    }

    #[cfg(target_os = "windows")]
    {
        Command::new("explorer")
            .arg(format!("/select,{path}"))
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-R", &path])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        let dir = target.parent().unwrap_or(target);
        Command::new("xdg-open")
            .arg(dir)
            .spawn()
            .map_err(|e| e.to_string())?;
    }

    Ok(())
}

#[tauri::command]
fn query_commands(raw: String, state: State<'_, AppState>) -> Result<Vec<CommandItem>, String> {
    let apps = state.apps.read().map_err(|e| e.to_string())?;
    let frec = state.frecency.read().ok();
    let booster = |key: &str, q: &str| -> u32 {
        frec.as_ref().map(|f| f.score_boost(key, q)).unwrap_or(0)
    };
    let ctx = CommandContext {
        apps: &apps,
        frecency_boost: Some(&booster),
    };
    Ok(state.extensions.query(&raw, &ctx, 4))
}

#[tauri::command]
fn run_as_admin(path: String) -> Result<(), String> {
    if !Path::new(&path).exists() {
        return Err(format!("目标可执行文件不存在: {path}"));
    }

    #[cfg(target_os = "windows")]
    {
        let escaped = path.replace('\'', "''");
        Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                &format!("Start-Process -FilePath '{escaped}' -Verb RunAs"),
            ])
            .spawn()
            .map_err(|e| format!("拉起管理员进程失败: {e}"))?;
        Ok(())
    }

    #[cfg(not(target_os = "windows"))]
    {
        Err("管理员权限启动（UAC RunAs）仅在 Windows 平台生效".into())
    }
}

#[tauri::command]
fn run_uninstall_command(path: String, args: Option<String>) -> Result<(), String> {
    let trimmed_path = path.trim();
    if trimmed_path.is_empty() {
        return Err("卸载命令路径为空".into());
    }

    #[cfg(target_os = "windows")]
    {
        let mut cmd = Command::new(trimmed_path);
        if let Some(arg_str) = args.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            // 对含引号/参数的卸载指令走 cmd /C 兼容 Windows 复杂参数解析（如 MsiExec /X{GUID}）
            if trimmed_path.eq_ignore_ascii_case("powershell.exe")
                || trimmed_path.eq_ignore_ascii_case("msiexec.exe")
                || arg_str.contains('"')
            {
                let full_line = format!("\"{trimmed_path}\" {arg_str}");
                Command::new("cmd")
                    .args(["/C", &full_line])
                    .spawn()
                    .map_err(|e| format!("启动卸载程序失败: {e}"))?;
                return Ok(());
            }
            for token in arg_str.split_whitespace() {
                cmd.arg(token);
            }
        }
        cmd.spawn().map_err(|e| format!("启动卸载程序失败: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let _ = args;
        if !Path::new(trimmed_path).exists() {
            return Err(format!("卸载程序不存在: {trimmed_path}"));
        }
        Command::new("open")
            .arg(trimmed_path)
            .spawn()
            .map_err(|e| format!("启动卸载程序失败: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    {
        let _ = args;
        Err("Linux 暂未启用图形卸载命令触发".into())
    }
}

#[tauri::command]
fn hide_main_window(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// 将悬浮窗定位到鼠标当前所在的显示器（水平居中、顶部 18% 黄金视觉位）
///
/// 兼容混合 DPI 多屏环境：
/// - macOS：`tao::cursor_position()` 乘了主屏 `scale_factor`，而每个 `Monitor::position()` 乘了自身 `scale_factor`，
///   并且 `set_outer_position(PhysicalPosition)` 会按窗口旧屏幕的缩放比折算；
///   因此必须全部归一化到 macOS 全局逻辑点坐标系（`CGDisplayBounds`），并用 `LogicalPosition` 定位。
/// - Windows / Linux：多屏虚拟桌面使用统一物理像素坐标，直接使用 `PhysicalPosition`。
fn position_window_on_cursor_monitor(app: &AppHandle, window: &WebviewWindow) {
    let Ok(win_size) = window.outer_size() else {
        return;
    };

    #[cfg(target_os = "macos")]
    {
        let primary_scale = window
            .primary_monitor()
            .ok()
            .flatten()
            .map(|m| m.scale_factor())
            .unwrap_or(1.0);
        let cursor_logical = app
            .cursor_position()
            .ok()
            .map(|p| (p.x / primary_scale, p.y / primary_scale));

        let monitors = window.available_monitors().unwrap_or_default();
        let target_monitor = cursor_logical
            .and_then(|(lx, ly)| {
                app.monitor_from_point(lx, ly).ok().flatten().or_else(|| {
                    monitors.iter().find(|m| {
                        let s = m.scale_factor().max(0.1);
                        let mx = m.position().x as f64 / s;
                        let my = m.position().y as f64 / s;
                        let mw = m.size().width as f64 / s;
                        let mh = m.size().height as f64 / s;
                        lx >= mx && lx < mx + mw && ly >= my && ly < my + mh
                    }).cloned()
                })
            })
            .or_else(|| window.primary_monitor().ok().flatten());

        if let Some(mon) = target_monitor {
            let mon_scale = mon.scale_factor().max(0.1);
            let mon_lx = mon.position().x as f64 / mon_scale;
            let mon_ly = mon.position().y as f64 / mon_scale;
            let mon_lw = mon.size().width as f64 / mon_scale;
            let mon_lh = mon.size().height as f64 / mon_scale;

            let win_scale = window.scale_factor().unwrap_or(mon_scale).max(0.1);
            let win_lw = win_size.width as f64 / win_scale;
            let win_lh = win_size.height as f64 / win_scale;

            let target_lx = mon_lx + ((mon_lw - win_lw) / 2.0).max(0.0);
            let top_offset = (mon_lh * 0.18).max(24.0);
            let max_ly = mon_ly + (mon_lh - win_lh).max(0.0);
            let target_ly = (mon_ly + top_offset).min(max_ly);

            info!(
                "多屏定位(macOS): cursor={:?}, monitor={:?} ({}x{} @{}x), target_logical=({:.0}, {:.0})",
                cursor_logical,
                mon.name(),
                mon_lw as i32,
                mon_lh as i32,
                mon_scale,
                target_lx,
                target_ly
            );
            let _ = window.set_position(tauri::LogicalPosition::new(target_lx, target_ly));
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        let cursor = app.cursor_position().ok();
        let monitors = window.available_monitors().unwrap_or_default();

        let target_monitor = cursor
            .and_then(|pos| {
                app.monitor_from_point(pos.x, pos.y)
                    .ok()
                    .flatten()
                    .or_else(|| {
                        monitors
                            .iter()
                            .find(|m| {
                                let mp = m.position();
                                let ms = m.size();
                                pos.x >= mp.x as f64
                                    && pos.x < (mp.x as f64 + ms.width as f64)
                                    && pos.y >= mp.y as f64
                                    && pos.y < (mp.y as f64 + ms.height as f64)
                            })
                            .cloned()
                    })
            })
            .or_else(|| window.primary_monitor().ok().flatten());

        if let Some(mon) = target_monitor {
            let mp = mon.position();
            let ms = mon.size();
            let x = mp.x + ((ms.width as i32 - win_size.width as i32) / 2).max(0);
            let top_offset = ((ms.height as f64 * 0.18) as i32).max(24);
            let max_y = mp.y + (ms.height as i32 - win_size.height as i32).max(0);
            let y = (mp.y + top_offset).min(max_y);
            let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
        }
    }
}

/// 强制将主悬浮窗口唤起至鼠标当前屏幕最前端并聚焦输入框
fn show_main_window(app: &AppHandle, window: &WebviewWindow) {
    let _ = window.set_visible_on_all_workspaces(true);
    position_window_on_cursor_monitor(app, window);
    let state = app.state::<AppState>();
    state.last_shown_ms.store(now_ms(), Ordering::Relaxed);

    #[cfg(target_os = "macos")]
    {
        let _ = app.show();
    }
    let _ = window.show();
    let _ = window.unminimize();
    // 跨屏切换缩放比后再补一次精确定位，避免 macOS 重算 window frame 偏移
    #[cfg(target_os = "macos")]
    position_window_on_cursor_monitor(app, window);
    let _ = window.set_always_on_top(true);
    let _ = window.set_focus();
    // 若用户未主动 Pin，保持置顶直到失焦自动隐藏，确保弹出瞬间压过所有常规窗口
    if !state.pinned.load(Ordering::Relaxed) {
        let _ = window.set_always_on_top(false);
    }
    let _ = window.emit("filex://shown", ());
}

/// 切换主悬浮窗口显隐（仅在“既可见又处于聚焦”时隐藏；否则一律拉起并聚焦）
fn toggle_main_window(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let is_visible = window.is_visible().unwrap_or(false);
    let is_focused = window.is_focused().unwrap_or(false);
    if is_visible && is_focused {
        let _ = window.hide();
    } else {
        show_main_window(app, &window);
    }
}

fn parse_shortcut_preset(preset: &str) -> Option<(Shortcut, &'static str)> {
    match preset {
        "alt+space" => Some((
            Shortcut::new(Some(Modifiers::ALT), Code::Space),
            if cfg!(target_os = "macos") {
                "Option+Space"
            } else {
                "Alt+Space"
            },
        )),
        "super+shift+space" => Some((
            Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Space),
            if cfg!(target_os = "macos") {
                "Cmd+Shift+Space"
            } else {
                "Win+Shift+Space"
            },
        )),
        "ctrl+shift+space" => Some((
            Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::Space),
            "Ctrl+Shift+Space",
        )),
        "alt+shift+space" => Some((
            Shortcut::new(Some(Modifiers::ALT | Modifiers::SHIFT), Code::Space),
            if cfg!(target_os = "macos") {
                "Option+Shift+Space"
            } else {
                "Alt+Shift+Space"
            },
        )),
        "alt+f" => Some((
            Shortcut::new(Some(Modifiers::ALT), Code::KeyF),
            if cfg!(target_os = "macos") {
                "Option+F"
            } else {
                "Alt+F"
            },
        )),
        _ => None,
    }
}

/// 按优先级依次尝试注册全局快捷键，自动绕开被系统或第三方启动器占用的组合
fn register_default_shortcut(app: &AppHandle) -> Option<String> {
    let candidates = if cfg!(target_os = "macos") {
        [
            "alt+space",
            "super+shift+space",
            "alt+shift+space",
            "ctrl+shift+space",
            "alt+f",
        ]
    } else {
        [
            "alt+space",
            "ctrl+shift+space",
            "alt+shift+space",
            "alt+f",
            "super+shift+space",
        ]
    };

    for preset in candidates {
        if let Some((shortcut, label)) = parse_shortcut_preset(preset) {
            match app.global_shortcut().register(shortcut) {
                Ok(()) => {
                    info!("已注册全局唤起快捷键: {label}");
                    return Some(label.to_string());
                }
                Err(err) => {
                    warn!("尝试注册快捷键 {label} 失败（可能被其他程序占用）: {err}");
                }
            }
        }
    }
    None
}

/// 初始化 macOS 顶部菜单栏 / Windows 系统托盘图标，避免窗口隐藏后无法找回
fn setup_system_tray(app: &AppHandle, shortcut_label: Option<&str>) {
    let toggle_label = match shortcut_label {
        Some(sc) => format!("显示 / 隐藏 FileX ({sc})"),
        None => "显示 / 隐藏 FileX".to_string(),
    };

    let Ok(toggle_item) = MenuItemBuilder::with_id("toggle", toggle_label).build(app) else {
        return;
    };
    let Ok(quit_item) = MenuItemBuilder::with_id("quit", "退出 FileX").build(app) else {
        return;
    };
    let Ok(menu) = MenuBuilder::new(app)
        .item(&toggle_item)
        .separator()
        .item(&quit_item)
        .build()
    else {
        return;
    };

    let mut builder = TrayIconBuilder::with_id("filex-tray")
        .menu(&menu)
        .tooltip("FileX - 极速搜索与磁盘透视")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => toggle_main_window(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_main_window(tray.app_handle());
            }
        });

    #[cfg(target_os = "macos")]
    {
        // macOS 菜单栏使用纯单色透明底 Template 图标，自动随系统深浅壁纸呈现纯白/纯黑
        const TRAY_RGBA: &[u8] = include_bytes!("../icons/tray-template.rgba");
        let template_icon = tauri::image::Image::new(TRAY_RGBA, 44, 44);
        builder = builder.icon_templated(template_icon);
    }

    #[cfg(not(target_os = "macos"))]
    {
        if let Some(icon) = app.default_window_icon().cloned() {
            builder = builder.icon(icon);
        }
    }

    if let Err(err) = builder.build(app) {
        warn!("创建系统托盘/菜单栏图标失败: {err}");
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn default_initial_roots() -> Vec<PathBuf> {
    if let Some(saved) = load_saved_roots() {
        return saved;
    }

    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(&profile);
            let mut dirs: Vec<PathBuf> = ["Desktop", "Downloads", "Documents", "Pictures"]
                .into_iter()
                .map(|sub| base.join(sub))
                .filter(|p| p.exists())
                .collect();
            if !dirs.is_empty() {
                return dirs;
            }
            dirs.push(base);
            return dirs;
        }
        return vec![PathBuf::from(r"C:\")];
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let base = PathBuf::from(&home);
            // 默认优先索引用户日常高频目录（下载、桌面、文稿、图片），兼顾秒级启动与高覆盖率
            let dirs: Vec<PathBuf> = ["Downloads", "Desktop", "Documents", "Pictures"]
                .into_iter()
                .map(|sub| base.join(sub))
                .filter(|p| p.exists())
                .collect();
            if !dirs.is_empty() {
                return dirs;
            }
            return vec![base];
        }
        if let Ok(cwd) = std::env::current_dir() {
            return vec![cwd];
        }
        vec![PathBuf::from("/")]
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("info")
        .compact()
        .try_init();

    tauri::Builder::default()
        .manage(AppState::new())
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(|app, _shortcut, event| {
                    if event.state() == ShortcutState::Pressed {
                        toggle_main_window(app);
                    }
                })
                .build(),
        )
        .on_window_event(|window, event| match event {
            // 关闭窗口时转为隐藏到后台，保持热键与菜单栏常驻（仅通过托盘菜单“退出 FileX”真正结束进程）
            WindowEvent::CloseRequested { api, .. } => {
                api.prevent_close();
                let _ = window.hide();
            }
            // 失焦自动隐藏（当未开启 Pin 锁定时，并在弹出后 250ms 防抖窗口之外生效）
            WindowEvent::Focused(false) => {
                let state = window.app_handle().state::<AppState>();
                let pinned = state.pinned.load(Ordering::Relaxed);
                let auto_hide = state.auto_hide_on_blur.load(Ordering::Relaxed);
                let elapsed = now_ms().saturating_sub(state.last_shown_ms.load(Ordering::Relaxed));
                if !pinned && auto_hide && elapsed > 250 {
                    let _ = window.hide();
                }
            }
            _ => {}
        })
        .setup(|app| {
            // macOS 设为 Accessory 策略：不在 Dock 栏和 Cmd+Tab 中常显，纯后台菜单栏常驻
            #[cfg(target_os = "macos")]
            {
                let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }

            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_visible_on_all_workspaces(true);
            }

            let active_label = register_default_shortcut(app.handle());
            {
                let state = app.state::<AppState>();
                if let Ok(mut guard) = state.active_shortcut.write() {
                    *guard = active_label.clone();
                };
            }
            setup_system_tray(app.handle(), active_label.as_deref());

            // 启动时优先探测后台 `filex-service`；仅在服务不可用时才在进程内预热索引
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let has_service = {
                    let state = handle.state::<AppState>();
                    matches!(
                        state.try_ipc(IpcRequest::Ping).await,
                        Some(IpcResponse::Pong { .. })
                    )
                };

                if has_service {
                    info!("已连接 FileX 后台常驻服务 (IPC)，复用常驻全盘索引");
                    return;
                }

                info!("未检测到运行中的 filex-service，启动内置引擎预热本地索引");
                let roots = default_initial_roots();
                info!("FileX 内置引擎初始索引目录: {:?}", roots);
                if let Ok(Ok(index)) =
                    tauri::async_runtime::spawn_blocking(move || SmartScanner.scan_roots(&roots))
                        .await
                {
                    let state = handle.state::<AppState>();
                    let stats = index.stats();
                    if let Ok(mut guard) = state.index.write() {
                        *guard = index;
                    };
                    info!(
                        "FileX 内置索引完成: {} 项，耗时 {} ms",
                        stats.total_entries, stats.scan_duration_ms
                    );
                    let _ = handle.emit("filex://index-ready", &stats);
                }

                if let Ok(mut apps) =
                    tauri::async_runtime::spawn_blocking(|| discover_installed_apps(None)).await
                {
                    let state = handle.state::<AppState>();
                    if let Ok(idx_guard) = state.index.read() {
                        enrich_apps_with_size_lookup(&mut apps, |dir| {
                            idx_guard.get_by_path(dir).map(|n| n.effective_size())
                        });
                    }
                    if let Ok(mut guard) = state.apps.write() {
                        *guard = apps;
                    };
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            reconnect_service,
            set_window_pin,
            set_global_shortcut,
            get_index_stats,
            search_entries,
            record_open_usage,
            preview_file,
            get_space_killers,
            scan_residuals,
            move_to_trash,
            open_system_apps_settings,
            query_commands,
            get_storage_overview,
            get_suggested_roots,
            reindex_paths,
            list_installed_apps,
            open_path,
            reveal_in_folder,
            run_as_admin,
            run_uninstall_command,
            hide_main_window,
        ])
        .run(tauri::generate_context!())
        .expect("启动 FileX 桌面应用失败");
}
