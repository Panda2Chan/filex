mod preview;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
#[cfg(target_os = "macos")]
use std::sync::{Arc, Mutex};
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use filex_app_analyzer::{
    discover_installed_apps, enrich_apps_with_size_lookup, scan_app_residuals,
};
#[cfg(target_os = "macos")]
use filex_core_index::IncrementalWatcher;
use filex_core_index::{
    analyze_space_killers, default_snapshot_path, inspect_storage, strip_windows_verbatim_prefix,
    summarize_heavy_dirs_parallel, FileIndex, FrecencyStore, ParallelWalkScanner, RawEntry,
    SmartScanner, VolumeScanner,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
use filex_extensions::{CommandContext, ExtensionRegistry};
use filex_ipc::IpcClient;
use filex_protocol::{
    AppKeyFile, CommandItem, FilePreview, IndexStats, InstalledApp, IpcRequest, IpcResponse,
    SearchQuery, SearchResponse, SpaceKillersReport, StorageOverview, WatcherStatus,
};
use serde::{Deserialize, Serialize};
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, WindowEvent};
#[cfg(desktop)]
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_plugin_updater::UpdaterExt;
use tracing::{info, warn};

/// 前端状态栏与设置面板展示的运行模式、偏好与悬浮窗行为状态
#[derive(Debug, Clone, Serialize)]
struct RuntimeStatus {
    /// `service-ipc` 表示正在直连后台 `filex-service`；`embedded` 表示使用内置索引
    mode: String,
    ipc_endpoint: String,
    service_connected: bool,
    watcher: WatcherStatus,
    pinned: bool,
    auto_hide_on_blur: bool,
    /// 是否已开启开机静默自启动（实时读取系统启动项真实状态，默认关闭）
    autostart_enabled: bool,
    /// 启动时自动静默索引全部本地磁盘
    index_all_volumes: bool,
    /// 是否在第一阶段快速检索后继续后台静默补全重型目录精确体积
    background_deep_index: bool,
    /// 是否将 `node_modules` / `target` / `Pods` 等重型依赖目录内部碎文件展开进搜索树（默认 false，仅汇总目录总大小）
    index_heavy_dirs: bool,
    /// 是否将内存索引压缩持久化到本地 `index.bin`，实现下次冷启动毫秒级恢复
    persist_index_snapshot: bool,
    /// 当前本地压缩快照 `index.bin` 磁盘大小（字节）
    snapshot_size_bytes: Option<u64>,
    /// 最近一次保存或加载快照的时间戳（毫秒）
    snapshot_saved_unix_ms: Option<i64>,
    /// 本次启动是否命中了本地持久化快照冷启动秒载
    loaded_from_snapshot: bool,
    /// 后台静默逐盘建索进度文案（如 `后台静默索引全盘 (2/3)：E:\`，空闲时为 None）
    background_scan_status: Option<String>,
    /// 安装包是否已内置 `filex-service.exe`（Windows 桌面端支持一键启用免 UAC 极速服务）
    service_bundled: bool,
    /// Windows 系统服务 `FileXIndexService` 是否已安装注册
    service_installed: bool,
    /// 本地用户配置目录路径（用于设置页快捷打开）
    config_dir: Option<String>,
    /// 当前实际注册生效的全局唤起热键展示文本（若全部冲突则为 None）
    active_shortcut: Option<String>,
    /// 当前实际注册生效的全局唤起热键规范键（如 `alt+space`、`ctrl+alt+f`）
    active_shortcut_preset: Option<String>,
    /// 是否正在执行启动后的首轮索引扫描
    indexing_initial: bool,
    /// 是否正在后台执行第二阶段深度体积补全（此时第一阶段搜索已完全可用）
    indexing_deep: bool,
    /// 当前运行中的应用版本号
    app_version: String,
}

/// 切换全局快捷键后的返回结果（包含规范键与展示标签）
#[derive(Debug, Clone, Serialize)]
struct ShortcutUpdateResult {
    preset: String,
    label: String,
}

/// 应用内置发现更新返回结果
#[derive(Debug, Clone, Serialize)]
struct UpdateInfo {
    current_version: String,
    available: bool,
    latest_version: Option<String>,
    notes: Option<String>,
    pub_date: Option<String>,
}

/// 下载并安装更新时的实时进度推送
#[derive(Debug, Clone, Serialize)]
struct UpdateProgressPayload {
    stage: String,
    downloaded: u64,
    total: Option<u64>,
    percent: Option<u8>,
}

/// 桌面宿主内存状态：优先转发至常驻 `filex-service`，服务未运行时自动无缝回退内置索引
struct AppState {
    ipc_client: IpcClient,
    service_connected: AtomicBool,
    pinned: AtomicBool,
    auto_hide_on_blur: AtomicBool,
    index_all_volumes: AtomicBool,
    background_deep_index: AtomicBool,
    index_heavy_dirs: AtomicBool,
    persist_index_snapshot: AtomicBool,
    snapshot_dirty: AtomicBool,
    loaded_from_snapshot: AtomicBool,
    snapshot_size_bytes: AtomicU64,
    snapshot_saved_unix_ms: AtomicI64,
    /// 记录最近一次弹出窗口的时间戳（毫秒），用于防抖避免刚唤起瞬间误触发失焦隐藏
    last_shown_ms: AtomicU64,
    /// 递增索引代数，防止旧一轮后台深扫覆盖用户刚刚切换的新索引范围
    index_generation: AtomicU64,
    indexing_initial: AtomicBool,
    indexing_deep: AtomicBool,
    background_scan_status: RwLock<Option<String>>,
    active_shortcut: RwLock<Option<String>>,
    active_shortcut_preset: RwLock<Option<String>>,
    tray_toggle_item: RwLock<Option<MenuItem<tauri::Wry>>>,
    configured_roots: RwLock<Vec<PathBuf>>,
    extensions: ExtensionRegistry,
    frecency: RwLock<FrecencyStore>,
    index: RwLock<FileIndex>,
    apps: RwLock<Vec<InstalledApp>>,
    /// macOS 桌面端内置引擎原生 FSEvents 实时监听器（免提权零轮询）
    #[cfg(target_os = "macos")]
    embedded_watcher: Arc<Mutex<Option<IncrementalWatcher>>>,
    #[cfg(target_os = "macos")]
    embedded_watcher_status: RwLock<WatcherStatus>,
}

impl AppState {
    fn new() -> Self {
        let frecency = FrecencyStore::default_storage_path()
            .map(|p| FrecencyStore::load_from_file(&p))
            .unwrap_or_default();
        let settings = load_user_settings();
        let initial_roots = resolve_initial_roots(&settings);
        Self {
            ipc_client: IpcClient::default_endpoint(),
            service_connected: AtomicBool::new(false),
            pinned: AtomicBool::new(settings.pinned),
            auto_hide_on_blur: AtomicBool::new(settings.auto_hide_on_blur),
            index_all_volumes: AtomicBool::new(settings.index_all_volumes),
            background_deep_index: AtomicBool::new(settings.background_deep_index),
            index_heavy_dirs: AtomicBool::new(settings.index_heavy_dirs),
            persist_index_snapshot: AtomicBool::new(settings.persist_index_snapshot),
            snapshot_dirty: AtomicBool::new(false),
            loaded_from_snapshot: AtomicBool::new(false),
            snapshot_size_bytes: AtomicU64::new(
                default_snapshot_path()
                    .and_then(|p| std::fs::metadata(p).ok())
                    .map(|m| m.len())
                    .unwrap_or(0),
            ),
            snapshot_saved_unix_ms: AtomicI64::new(0),
            last_shown_ms: AtomicU64::new(now_ms()),
            index_generation: AtomicU64::new(0),
            indexing_initial: AtomicBool::new(true),
            indexing_deep: AtomicBool::new(false),
            background_scan_status: RwLock::new(None),
            active_shortcut: RwLock::new(None),
            active_shortcut_preset: RwLock::new(None),
            tray_toggle_item: RwLock::new(None),
            configured_roots: RwLock::new(initial_roots),
            extensions: ExtensionRegistry::with_builtins(),
            frecency: RwLock::new(frecency),
            index: RwLock::new(FileIndex::default()),
            apps: RwLock::new(Vec::new()),
            #[cfg(target_os = "macos")]
            embedded_watcher: Arc::new(Mutex::new(None)),
            #[cfg(target_os = "macos")]
            embedded_watcher_status: RwLock::new(WatcherStatus {
                active: false,
                backend: "fsevents".into(),
                watched_roots: Vec::new(),
                events_applied: 0,
                last_event_unix_ms: None,
            }),
        }
    }

    async fn try_ipc(&self, req: IpcRequest) -> Option<IpcResponse> {
        match self.ipc_client.request(&req).await {
            Ok(resp) => {
                self.service_connected.store(true, Ordering::Relaxed);
                Some(resp)
            }
            Err(err) => {
                let was_connected = self.service_connected.load(Ordering::Relaxed);
                if was_connected {
                    warn!("FileX IPC 请求短暂失败（准备自动重试验证）: {err}");
                    // 已连接状态下遇偶发忙/抖动时先自动重试一次，避免打开设置页等并发操作误判为断开
                    if !matches!(req, IpcRequest::Reindex { .. }) {
                        tokio::time::sleep(Duration::from_millis(35)).await;
                        if let Ok(resp) = self.ipc_client.request(&req).await {
                            self.service_connected.store(true, Ordering::Relaxed);
                            return Some(resp);
                        }
                    }
                    // 若仍失败且原请求不是 Ping，用轻量 Ping 确认服务是否真的已退出
                    if !matches!(req, IpcRequest::Ping)
                        && matches!(
                            self.ipc_client.request(&IpcRequest::Ping).await,
                            Ok(IpcResponse::Pong { .. })
                        )
                    {
                        self.service_connected.store(true, Ordering::Relaxed);
                        return None;
                    }
                    warn!("FileX 后台 IPC 服务已失联，降级回内置引擎: {err}");
                }
                self.service_connected.store(false, Ordering::Relaxed);
                None
            }
        }
    }
}

#[tauri::command]
async fn get_runtime_status(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    let watcher = match state.try_ipc(IpcRequest::GetWatcherStatus).await {
        Some(IpcResponse::WatcherStatus(ws)) => ws,
        _ => {
            #[cfg(target_os = "macos")]
            {
                let mut status = state
                    .embedded_watcher_status
                    .read()
                    .map(|g| g.clone())
                    .unwrap_or(WatcherStatus {
                        active: false,
                        backend: "fsevents".into(),
                        watched_roots: Vec::new(),
                        events_applied: 0,
                        last_event_unix_ms: None,
                    });
                if status.watched_roots.is_empty() {
                    status.watched_roots = state
                        .index
                        .read()
                        .map(|g| g.stats().roots)
                        .unwrap_or_default();
                }
                status
            }
            #[cfg(not(target_os = "macos"))]
            {
                let mut watched_roots = state
                    .index
                    .read()
                    .map(|g| g.stats().roots)
                    .unwrap_or_default();
                if watched_roots.is_empty() {
                    if let Ok(configured) = state.configured_roots.read() {
                        watched_roots = configured
                            .iter()
                            .map(|p| p.to_string_lossy().into_owned())
                            .collect();
                    }
                }
                WatcherStatus {
                    active: false,
                    backend: "embedded-static".into(),
                    watched_roots,
                    events_applied: 0,
                    last_event_unix_ms: None,
                }
            }
        }
    };

    let connected = state.service_connected.load(Ordering::Relaxed);
    let active_shortcut = state.active_shortcut.read().ok().and_then(|g| g.clone());
    let active_shortcut_preset = state
        .active_shortcut_preset
        .read()
        .ok()
        .and_then(|g| g.clone());
    let background_scan_status = state
        .background_scan_status
        .read()
        .ok()
        .and_then(|g| g.clone());
    let service_bundled = find_bundled_service_exe(&app).is_some();
    let service_installed = tauri::async_runtime::spawn_blocking(is_windows_service_installed)
        .await
        .unwrap_or(false);
    let autostart_enabled = {
        #[cfg(desktop)]
        {
            app.autolaunch().is_enabled().unwrap_or(false)
        }
        #[cfg(not(desktop))]
        {
            false
        }
    };
    let snap_bytes = state.snapshot_size_bytes.load(Ordering::Relaxed);
    let snap_saved = state.snapshot_saved_unix_ms.load(Ordering::Relaxed);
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
        autostart_enabled,
        index_all_volumes: state.index_all_volumes.load(Ordering::Relaxed),
        background_deep_index: state.background_deep_index.load(Ordering::Relaxed),
        index_heavy_dirs: state.index_heavy_dirs.load(Ordering::Relaxed),
        persist_index_snapshot: state.persist_index_snapshot.load(Ordering::Relaxed),
        snapshot_size_bytes: if snap_bytes > 0 {
            Some(snap_bytes)
        } else {
            None
        },
        snapshot_saved_unix_ms: if snap_saved > 0 {
            Some(snap_saved)
        } else {
            None
        },
        loaded_from_snapshot: state.loaded_from_snapshot.load(Ordering::Relaxed),
        background_scan_status,
        service_bundled,
        service_installed,
        config_dir: config_dir_path().map(|p| p.to_string_lossy().into_owned()),
        active_shortcut,
        active_shortcut_preset,
        indexing_initial: state.indexing_initial.load(Ordering::Relaxed),
        indexing_deep: state.indexing_deep.load(Ordering::Relaxed),
        app_version: app.package_info().version.to_string(),
    })
}

#[tauri::command]
async fn check_for_update(app: AppHandle) -> Result<UpdateInfo, String> {
    let current_version = app.package_info().version.to_string();
    let updater = app
        .updater()
        .map_err(|e| format!("初始化内置更新引擎失败: {e}"))?;
    match updater
        .check()
        .await
        .map_err(|e| format!("检查更新失败（请确认网络连接）: {e}"))?
    {
        Some(update) => Ok(UpdateInfo {
            current_version,
            available: true,
            latest_version: Some(update.version.clone()),
            notes: update.body.clone(),
            pub_date: update.date.map(|d| d.to_string()),
        }),
        None => Ok(UpdateInfo {
            current_version,
            available: false,
            latest_version: None,
            notes: None,
            pub_date: None,
        }),
    }
}

#[tauri::command]
async fn download_and_install_update(app: AppHandle) -> Result<(), String> {
    let updater = app
        .updater()
        .map_err(|e| format!("初始化内置更新引擎失败: {e}"))?;
    let Some(update) = updater
        .check()
        .await
        .map_err(|e| format!("拉取新版本信息失败: {e}"))?
    else {
        return Err("当前已是最新版本，无需更新".into());
    };

    let _ = app.emit(
        "filex://update-progress",
        UpdateProgressPayload {
            stage: "downloading".into(),
            downloaded: 0,
            total: None,
            percent: Some(0),
        },
    );

    let mut downloaded: u64 = 0;
    let mut last_percent: Option<u8> = None;
    let app_for_chunk = app.clone();
    let app_for_finish = app.clone();

    update
        .download_and_install(
            move |chunk_length, content_length| {
                downloaded = downloaded.saturating_add(chunk_length as u64);
                let percent = content_length.and_then(|total| {
                    if total > 0 {
                        Some(((downloaded.saturating_mul(100) / total).min(100)) as u8)
                    } else {
                        None
                    }
                });
                if percent != last_percent || downloaded == chunk_length as u64 {
                    last_percent = percent;
                    let _ = app_for_chunk.emit(
                        "filex://update-progress",
                        UpdateProgressPayload {
                            stage: "downloading".into(),
                            downloaded,
                            total: content_length,
                            percent,
                        },
                    );
                }
            },
            move || {
                let _ = app_for_finish.emit(
                    "filex://update-progress",
                    UpdateProgressPayload {
                        stage: "installing".into(),
                        downloaded,
                        total: None,
                        percent: Some(100),
                    },
                );
            },
        )
        .await
        .map_err(|e| format!("下载或校验安装更新失败: {e}"))?;

    let _ = app.emit(
        "filex://update-progress",
        UpdateProgressPayload {
            stage: "restarting".into(),
            downloaded,
            total: None,
            percent: Some(100),
        },
    );

    let app_for_restart = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(350)).await;
        app_for_restart.restart();
    });

    Ok(())
}

#[tauri::command]
fn set_global_shortcut(
    preset: String,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<ShortcutUpdateResult, String> {
    let (shortcut, label, canonical_preset) = parse_shortcut_spec(&preset)
        .ok_or_else(|| format!("不支持或无效的快捷键组合: {preset}（请包含修饰键或使用 F1-F12）"))?;

    let prev_preset = state
        .active_shortcut_preset
        .read()
        .ok()
        .and_then(|g| g.clone());

    // 若目标组合键就是当前已生效热键，直接确保落盘并返回
    if prev_preset.as_deref() == Some(canonical_preset.as_str()) {
        save_shortcut_preset(&canonical_preset);
        return Ok(ShortcutUpdateResult {
            preset: canonical_preset,
            label,
        });
    }

    let _ = app.global_shortcut().unregister_all();
    if let Err(e) = app.global_shortcut().register(shortcut) {
        // 注册失败时立即恢复原先有效的热键，避免用户陷入无热键可用状态
        if let Some(ref prev) = prev_preset {
            if let Some((prev_sc, _, _)) = parse_shortcut_spec(prev) {
                let _ = app.global_shortcut().register(prev_sc);
            }
        }
        return Err(format!(
            "快捷键 {label} 已被系统或其他应用占用，请更换其他组合键（{e}）"
        ));
    }

    if let Ok(mut guard) = state.active_shortcut.write() {
        *guard = Some(label.clone());
    }
    if let Ok(mut guard) = state.active_shortcut_preset.write() {
        *guard = Some(canonical_preset.clone());
    }
    if let Ok(guard) = state.tray_toggle_item.read() {
        if let Some(item) = guard.as_ref() {
            let _ = item.set_text(format!("显示 / 隐藏 FileX ({label})"));
        }
    }
    save_shortcut_preset(&canonical_preset);
    info!("已切换并持久化全局唤起快捷键: {label} ({canonical_preset})");
    Ok(ShortcutUpdateResult {
        preset: canonical_preset,
        label,
    })
}

#[tauri::command]
async fn reconnect_service(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    let _ = state.try_ipc(IpcRequest::Ping).await;
    get_runtime_status(app, state).await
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
    let mut settings = load_user_settings();
    settings.pinned = pinned;
    save_user_settings(&settings);
    Ok(pinned)
}

#[tauri::command]
fn set_auto_hide_on_blur(enabled: bool, state: State<'_, AppState>) -> Result<bool, String> {
    state.auto_hide_on_blur.store(enabled, Ordering::Relaxed);
    let mut settings = load_user_settings();
    settings.auto_hide_on_blur = enabled;
    save_user_settings(&settings);
    Ok(enabled)
}

#[tauri::command]
fn set_autostart(enabled: bool, app: AppHandle) -> Result<bool, String> {
    #[cfg(desktop)]
    {
        let manager = app.autolaunch();
        if enabled {
            manager
                .enable()
                .map_err(|e| format!("开启开机自启动失败: {e}"))?;
        } else {
            manager
                .disable()
                .map_err(|e| format!("关闭开机自启动失败: {e}"))?;
        }
        Ok(manager.is_enabled().unwrap_or(enabled))
    }
    #[cfg(not(desktop))]
    {
        let _ = (enabled, app);
        Err("当前平台不支持开机自启动".into())
    }
}

#[tauri::command]
async fn set_index_preferences(
    index_all_volumes: bool,
    background_deep_index: bool,
    index_heavy_dirs: Option<bool>,
    persist_index_snapshot: Option<bool>,
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    let prev_all = state
        .index_all_volumes
        .swap(index_all_volumes, Ordering::Relaxed);
    state
        .background_deep_index
        .store(background_deep_index, Ordering::Relaxed);

    let next_heavy = index_heavy_dirs
        .unwrap_or_else(|| state.index_heavy_dirs.load(Ordering::Relaxed));
    let prev_heavy = state
        .index_heavy_dirs
        .swap(next_heavy, Ordering::Relaxed);

    let next_persist = persist_index_snapshot
        .unwrap_or_else(|| state.persist_index_snapshot.load(Ordering::Relaxed));
    let prev_persist = state
        .persist_index_snapshot
        .swap(next_persist, Ordering::Relaxed);

    let mut settings = load_user_settings();
    settings.index_all_volumes = index_all_volumes;
    settings.background_deep_index = background_deep_index;
    settings.index_heavy_dirs = next_heavy;
    settings.persist_index_snapshot = next_persist;
    save_user_settings(&settings);

    if !next_persist && prev_persist {
        remove_snapshot_file(&state);
    } else if next_persist && !prev_persist {
        spawn_save_snapshot(app.clone());
    }

    // 若刚开启“启动时自动静默索引全部本地磁盘”，或切换了重型依赖目录展开策略，立即后台刷新索引
    let need_rebuild = !state.service_connected.load(Ordering::Relaxed)
        && ((index_all_volumes && !prev_all) || (next_heavy != prev_heavy));
    if need_rebuild {
        if index_all_volumes {
            let all_roots = discover_all_local_volume_roots();
            if !all_roots.is_empty() {
                if let Ok(mut guard) = state.configured_roots.write() {
                    *guard = all_roots.clone();
                };
                save_indexed_roots(&all_roots);
                spawn_progressive_silent_index(app.clone());
            }
        } else {
            let roots = state
                .configured_roots
                .read()
                .map(|g| g.clone())
                .unwrap_or_else(|_| default_initial_roots());
            spawn_background_custom_reindex(app.clone(), roots);
        }
    }

    get_runtime_status(app, state).await
}

#[tauri::command]
async fn install_background_service(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    #[cfg(windows)]
    {
        let service_exe = find_bundled_service_exe(&app).ok_or_else(|| {
            "未在安装目录找到内置的 filex-service.exe（请使用新版 Windows 安装包安装）".to_string()
        })?;
        let escaped = service_exe.to_string_lossy().replace('\'', "''");
        let ps_script = format!(
            "$p = Start-Process -FilePath '{escaped}' -ArgumentList 'install' -WindowStyle Hidden -Verb RunAs -PassThru -Wait; exit $p.ExitCode"
        );

        let status = tauri::async_runtime::spawn_blocking(move || {
            Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", &ps_script])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
        })
        .await
        .map_err(|e| format!("拉起提权安装任务失败: {e}"))?
        .map_err(|e| format!("启动 PowerShell 提权失败: {e}"))?;

        if !status.success() {
            return Err("服务安装未完成（可能取消了 UAC 授权或权限不足）".into());
        }

        // 等待后台服务完成初始 $MFT 扫描并开启 Named Pipe（最多轮询 8.4 秒）
        for _ in 0..24 {
            if matches!(
                state.try_ipc(IpcRequest::Ping).await,
                Some(IpcResponse::Pong { .. })
            ) {
                state.index_generation.fetch_add(1, Ordering::Relaxed);
                state.indexing_initial.store(false, Ordering::Relaxed);
                state.indexing_deep.store(false, Ordering::Relaxed);
                set_bg_scan_status(&app, None);
                if let Some(IpcResponse::Stats(stats)) = state.try_ipc(IpcRequest::GetStats).await {
                    let _ = app.emit("filex://index-ready", &stats);
                }
                break;
            }
            tokio::time::sleep(Duration::from_millis(350)).await;
        }

        get_runtime_status(app, state).await
    }

    #[cfg(not(windows))]
    {
        let _ = (app, state);
        Err("一键安装 Windows 后台服务仅在 Windows 平台可用".into())
    }
}

#[tauri::command]
async fn uninstall_background_service(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<RuntimeStatus, String> {
    #[cfg(windows)]
    {
        let service_exe = find_bundled_service_exe(&app);
        let ps_script = if let Some(exe) = service_exe {
            let escaped = exe.to_string_lossy().replace('\'', "''");
            format!(
                "$p = Start-Process -FilePath '{escaped}' -ArgumentList 'uninstall' -WindowStyle Hidden -Verb RunAs -PassThru -Wait; exit $p.ExitCode"
            )
        } else {
            "$p = Start-Process -FilePath 'cmd.exe' -ArgumentList '/C sc.exe stop FileXIndexService & timeout /t 1 /nobreak >nul & sc.exe delete FileXIndexService' -WindowStyle Hidden -Verb RunAs -PassThru -Wait; exit $p.ExitCode"
                .to_string()
        };

        let status = tauri::async_runtime::spawn_blocking(move || {
            Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", &ps_script])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
        })
        .await
        .map_err(|e| format!("拉起提权卸载任务失败: {e}"))?
        .map_err(|e| format!("启动 PowerShell 提权失败: {e}"))?;

        if !status.success() {
            return Err("服务卸载未完成（可能取消了 UAC 授权）".into());
        }

        state.service_connected.store(false, Ordering::Relaxed);
        let embedded_empty = state
            .index
            .read()
            .map(|g| g.stats().total_entries == 0)
            .unwrap_or(true);
        if embedded_empty {
            if state.index_all_volumes.load(Ordering::Relaxed) {
                spawn_progressive_silent_index(app.clone());
            } else {
                let roots = state
                    .configured_roots
                    .read()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| default_initial_roots());
                spawn_background_custom_reindex(app.clone(), roots);
            }
        }

        get_runtime_status(app, state).await
    }

    #[cfg(not(windows))]
    {
        let _ = (app, state);
        Err("Windows 后台服务管理仅在 Windows 平台可用".into())
    }
}

fn find_bundled_service_exe(app: &AppHandle) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let is_real_binary = |p: &Path| {
            p.is_file() && p.metadata().map(|m| m.len() > 0).unwrap_or(false)
        };
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let beside = dir.join("filex-service.exe");
                if is_real_binary(&beside) {
                    return Some(beside);
                }
            }
        }
        if let Ok(res) = app
            .path()
            .resolve("filex-service.exe", tauri::path::BaseDirectory::Resource)
        {
            if is_real_binary(&res) {
                return Some(res);
            }
        }
        None
    }
    #[cfg(not(windows))]
    {
        let _ = app;
        None
    }
}

fn is_windows_service_installed() -> bool {
    #[cfg(windows)]
    {
        Command::new("sc.exe")
            .args(["query", "FileXIndexService"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn set_bg_scan_status(app: &AppHandle, status: Option<String>) {
    {
        let state = app.state::<AppState>();
        if let Ok(mut guard) = state.background_scan_status.write() {
            *guard = status.clone();
        };
    }
    let _ = app.emit("filex://bg-scan-status", status);
}

#[tauri::command]
fn open_config_dir() -> Result<(), String> {
    let dir = config_dir_path().ok_or_else(|| "无法定位用户配置目录".to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建配置目录失败: {e}"))?;
    open_path(dir.to_string_lossy().into_owned())
}

#[tauri::command]
async fn get_index_stats(state: State<'_, AppState>) -> Result<IndexStats, String> {
    if let Some(IpcResponse::Stats(stats)) = state.try_ipc(IpcRequest::GetStats).await {
        return Ok(stats);
    }
    let mut stats = state.index.read().map_err(|e| e.to_string())?.stats();
    if stats.roots.is_empty() {
        if let Ok(configured) = state.configured_roots.read() {
            stats.roots = configured
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
        }
    }
    Ok(stats)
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
        if guard.remove_path(&target) {
            state.snapshot_dirty.store(true, Ordering::Relaxed);
        }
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

fn default_true() -> bool {
    true
}

/// 持久化在用户配置目录的索引范围、快捷键与行为偏好设置
#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserSettings {
    #[serde(default)]
    indexed_roots: Vec<String>,
    #[serde(default)]
    shortcut_preset: Option<String>,
    #[serde(default = "default_true")]
    auto_hide_on_blur: bool,
    #[serde(default)]
    pinned: bool,
    #[serde(default = "default_true")]
    index_all_volumes: bool,
    #[serde(default = "default_true")]
    background_deep_index: bool,
    #[serde(default)]
    index_heavy_dirs: bool,
    #[serde(default = "default_true")]
    persist_index_snapshot: bool,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            indexed_roots: Vec::new(),
            shortcut_preset: None,
            auto_hide_on_blur: true,
            pinned: false,
            index_all_volumes: true,
            background_deep_index: true,
            index_heavy_dirs: false,
            persist_index_snapshot: true,
        }
    }
}

/// 推荐的一键勾选索引目录
#[derive(Debug, Clone, Serialize)]
struct SuggestedRoot {
    label: String,
    path: String,
}

fn config_dir_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var("APPDATA")
            .ok()
            .map(|base| PathBuf::from(base).join("FileX"))
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME")
            .ok()
            .map(|home| PathBuf::from(home).join(".config").join("filex"))
    }
}

fn settings_file_path() -> Option<PathBuf> {
    config_dir_path().map(|dir| dir.join("settings.json"))
}

fn load_user_settings() -> UserSettings {
    let Some(path) = settings_file_path() else {
        return UserSettings::default();
    };
    let Ok(raw) = std::fs::read_to_string(path) else {
        return UserSettings::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_user_settings(settings: &UserSettings) {
    let Some(path) = settings_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(bytes) = serde_json::to_vec_pretty(settings) {
        let _ = std::fs::write(path, bytes);
    }
}

fn clean_and_dedup_roots(roots: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(roots.len());
    for root in roots {
        let clean = strip_windows_verbatim_prefix(root);
        let raw = clean.to_string_lossy();
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        #[cfg(windows)]
        let (key, display_path) = {
            let mut normalized = trimmed.replace('/', "\\");
            while normalized.len() > 3 && normalized.ends_with('\\') {
                normalized.pop();
            }
            if normalized.len() == 2 && normalized.ends_with(':') {
                normalized.push('\\');
            }
            let k = normalized.to_lowercase();
            (k, normalized)
        };
        #[cfg(not(windows))]
        let (key, display_path) = {
            let mut normalized = trimmed.to_string();
            while normalized.len() > 1 && normalized.ends_with('/') {
                normalized.pop();
            }
            (normalized.clone(), normalized)
        };
        if seen.insert(key) {
            out.push(PathBuf::from(display_path));
        }
    }
    out
}

fn load_saved_roots() -> Option<Vec<PathBuf>> {
    let settings = load_user_settings();
    let roots: Vec<PathBuf> = clean_and_dedup_roots(
        settings
            .indexed_roots
            .into_iter()
            .map(PathBuf::from)
            .collect(),
    )
    .into_iter()
    .filter(|p| p.exists())
    .collect();
    if roots.is_empty() {
        None
    } else {
        Some(roots)
    }
}

fn save_indexed_roots(roots: &[PathBuf]) {
    let clean = clean_and_dedup_roots(roots.to_vec());
    let mut settings = load_user_settings();
    settings.indexed_roots = clean
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    save_user_settings(&settings);
}

fn load_saved_shortcut_preset() -> Option<String> {
    let settings = load_user_settings();
    settings
        .shortcut_preset
        .and_then(|p| parse_shortcut_spec(&p).map(|(_, _, canonical)| canonical))
}

fn save_shortcut_preset(preset: &str) {
    let mut settings = load_user_settings();
    settings.shortcut_preset = Some(preset.to_string());
    save_user_settings(&settings);
}

fn discover_all_local_volume_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let roots: Vec<PathBuf> = filex_core_index::list_disk_volumes()
            .into_iter()
            .map(|d| PathBuf::from(d.mount_point))
            .filter(|p| p.exists())
            .collect();
        clean_and_dedup_roots(roots)
    }
    #[cfg(not(windows))]
    {
        let mut roots = Vec::new();
        if let Ok(home) = std::env::var("HOME") {
            roots.extend(discover_unix_home_roots(Path::new(&home)));
        }
        let apps = PathBuf::from("/Applications");
        if apps.exists() {
            roots.push(apps);
        }
        clean_and_dedup_roots(roots)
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
            for dir in discover_unix_home_roots(&base) {
                let name = dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| dir.to_string_lossy().into_owned());
                list.push(SuggestedRoot {
                    label: friendly_unix_dir_label(&name),
                    path: dir.to_string_lossy().into_owned(),
                });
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
    let target_roots: Vec<PathBuf> = clean_and_dedup_roots(if roots.is_empty() {
        default_initial_roots()
    } else {
        roots
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    });

    if !target_roots.is_empty() {
        if let Ok(mut guard) = state.configured_roots.write() {
            *guard = target_roots.clone();
        };
        save_indexed_roots(&target_roots);
        // 若用户显式限定为非全盘子目录，自动关闭“自动静默索引全部本地磁盘”以尊重用户的自定义范围
        if !roots.is_empty() {
            let all_vols = discover_all_local_volume_roots();
            let covers_all = !all_vols.is_empty()
                && all_vols.iter().all(|v| is_path_under_any(v, &target_roots));
            if !covers_all && state.index_all_volumes.load(Ordering::Relaxed) {
                state.index_all_volumes.store(false, Ordering::Relaxed);
                let mut settings = load_user_settings();
                settings.index_all_volumes = false;
                save_user_settings(&settings);
            }
        }
    }
    set_bg_scan_status(&app, None);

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

    let generation = state.index_generation.fetch_add(1, Ordering::Relaxed) + 1;
    let fast_roots = target_roots.clone();
    let new_index =
        tauri::async_runtime::spawn_blocking(move || SmartScanner.scan_roots_fast(&fast_roots))
            .await
            .map_err(|e| format!("后台索引任务执行失败: {e}"))?
            .map_err(|e| e.to_string())?;

    let stats = new_index.stats();
    let watched_roots: Vec<PathBuf> = stats.roots.iter().map(PathBuf::from).collect();
    {
        let mut guard = state.index.write().map_err(|e| e.to_string())?;
        *guard = new_index;
    }
    sync_embedded_watcher(&app, watched_roots);
    state.indexing_initial.store(false, Ordering::Relaxed);
    let _ = app.emit("filex://index-ready", &stats);

    // 若本次首扫走的是快速剪枝模式且用户开启了后台静默体积补全，异步汇总重型目录体积
    if stats.scanner_backend == "parallel-walk-fast"
        && state.background_deep_index.load(Ordering::Relaxed)
    {
        spawn_deep_index_refresh(app.clone(), target_roots, generation);
    } else {
        state.indexing_deep.store(false, Ordering::Relaxed);
        let _ = app.emit("filex://index-progress", false);
        spawn_save_snapshot(app.clone());
    }
    Ok(stats)
}

#[tauri::command]
async fn list_installed_apps(
    query: Option<String>,
    refresh: Option<bool>,
    state: State<'_, AppState>,
) -> Result<Vec<InstalledApp>, String> {
    // Windows 下 `filex-service` 以 LocalSystem 运行于会话 0，看不到当前用户的 HKCU 与开始菜单快捷方式，
    // 因此 Windows 桌面端始终在当前用户会话中本地扫描应用列表；非 Windows 平台仍可按需复用 IPC 列表。
    #[cfg(not(windows))]
    if !refresh.unwrap_or(false) && state.service_connected.load(Ordering::Relaxed) {
        if let Some(IpcResponse::Apps { apps }) = state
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

/// 解析任意全局快捷键表达式（支持预设与自定义录制，如 `alt+space`、`ctrl+alt+f`、`f9`）
///
/// 返回 `(Shortcut, 平台展示文案, 规范化小写键)`。
/// 为避免全局劫持普通输入键，除 `F1`–`F12` 功能键外必须至少包含一个修饰键。
fn parse_shortcut_spec(raw: &str) -> Option<(Shortcut, String, String)> {
    let mut has_ctrl = false;
    let mut has_alt = false;
    let mut has_shift = false;
    let mut has_super = false;
    let mut key_code: Option<(Code, &'static str, &'static str)> = None;

    for part in raw.split('+').map(str::trim).filter(|s| !s.is_empty()) {
        let token = part.to_ascii_lowercase();
        match token.as_str() {
            "ctrl" | "control" => has_ctrl = true,
            "alt" | "option" | "opt" => has_alt = true,
            "shift" => has_shift = true,
            "super" | "meta" | "cmd" | "command" | "win" => has_super = true,
            "cmdorctrl" | "commandorcontrol" => {
                if cfg!(target_os = "macos") {
                    has_super = true;
                } else {
                    has_ctrl = true;
                }
            }
            _ => {
                if key_code.is_some() {
                    return None;
                }
                key_code = parse_key_code(&token);
                key_code?;
            }
        }
    }

    let (code, canonical_key, display_key) = key_code?;
    let is_fn_key = matches!(
        code,
        Code::F1
            | Code::F2
            | Code::F3
            | Code::F4
            | Code::F5
            | Code::F6
            | Code::F7
            | Code::F8
            | Code::F9
            | Code::F10
            | Code::F11
            | Code::F12
    );
    let any_mod = has_ctrl || has_alt || has_shift || has_super;
    if !any_mod && !is_fn_key {
        return None;
    }

    let mut mods: Option<Modifiers> = None;
    let mut add_mod = |m: Modifiers| {
        mods = Some(match mods {
            Some(existing) => existing | m,
            None => m,
        });
    };

    let mut canonical_parts: Vec<&'static str> = Vec::with_capacity(5);
    let mut display_parts: Vec<&'static str> = Vec::with_capacity(5);

    if has_ctrl {
        add_mod(Modifiers::CONTROL);
        canonical_parts.push("ctrl");
        display_parts.push("Ctrl");
    }
    if has_alt {
        add_mod(Modifiers::ALT);
        canonical_parts.push("alt");
        display_parts.push(if cfg!(target_os = "macos") {
            "Option"
        } else {
            "Alt"
        });
    }
    if has_shift {
        add_mod(Modifiers::SHIFT);
        canonical_parts.push("shift");
        display_parts.push("Shift");
    }
    if has_super {
        add_mod(Modifiers::SUPER);
        canonical_parts.push("super");
        display_parts.push(if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Win"
        });
    }

    canonical_parts.push(canonical_key);
    display_parts.push(display_key);

    Some((
        Shortcut::new(mods, code),
        display_parts.join("+"),
        canonical_parts.join("+"),
    ))
}

fn parse_key_code(token: &str) -> Option<(Code, &'static str, &'static str)> {
    match token {
        "space" => Some((Code::Space, "space", "Space")),
        "tab" => Some((Code::Tab, "tab", "Tab")),
        "backquote" | "`" => Some((Code::Backquote, "backquote", "`")),
        "minus" | "-" => Some((Code::Minus, "minus", "-")),
        "equal" | "=" => Some((Code::Equal, "equal", "=")),
        "bracketleft" | "[" => Some((Code::BracketLeft, "bracketleft", "[")),
        "bracketright" | "]" => Some((Code::BracketRight, "bracketright", "]")),
        "backslash" | "\\" => Some((Code::Backslash, "backslash", "\\")),
        "semicolon" | ";" => Some((Code::Semicolon, "semicolon", ";")),
        "quote" | "'" => Some((Code::Quote, "quote", "'")),
        "comma" | "," => Some((Code::Comma, "comma", ",")),
        "period" | "." => Some((Code::Period, "period", ".")),
        "slash" | "/" => Some((Code::Slash, "slash", "/")),
        "a" | "keya" => Some((Code::KeyA, "a", "A")),
        "b" | "keyb" => Some((Code::KeyB, "b", "B")),
        "c" | "keyc" => Some((Code::KeyC, "c", "C")),
        "d" | "keyd" => Some((Code::KeyD, "d", "D")),
        "e" | "keye" => Some((Code::KeyE, "e", "E")),
        "f" | "keyf" => Some((Code::KeyF, "f", "F")),
        "g" | "keyg" => Some((Code::KeyG, "g", "G")),
        "h" | "keyh" => Some((Code::KeyH, "h", "H")),
        "i" | "keyi" => Some((Code::KeyI, "i", "I")),
        "j" | "keyj" => Some((Code::KeyJ, "j", "J")),
        "k" | "keyk" => Some((Code::KeyK, "k", "K")),
        "l" | "keyl" => Some((Code::KeyL, "l", "L")),
        "m" | "keym" => Some((Code::KeyM, "m", "M")),
        "n" | "keyn" => Some((Code::KeyN, "n", "N")),
        "o" | "keyo" => Some((Code::KeyO, "o", "O")),
        "p" | "keyp" => Some((Code::KeyP, "p", "P")),
        "q" | "keyq" => Some((Code::KeyQ, "q", "Q")),
        "r" | "keyr" => Some((Code::KeyR, "r", "R")),
        "s" | "keys" => Some((Code::KeyS, "s", "S")),
        "t" | "keyt" => Some((Code::KeyT, "t", "T")),
        "u" | "keyu" => Some((Code::KeyU, "u", "U")),
        "v" | "keyv" => Some((Code::KeyV, "v", "V")),
        "w" | "keyw" => Some((Code::KeyW, "w", "W")),
        "x" | "keyx" => Some((Code::KeyX, "x", "X")),
        "y" | "keyy" => Some((Code::KeyY, "y", "Y")),
        "z" | "keyz" => Some((Code::KeyZ, "z", "Z")),
        "0" | "digit0" => Some((Code::Digit0, "0", "0")),
        "1" | "digit1" => Some((Code::Digit1, "1", "1")),
        "2" | "digit2" => Some((Code::Digit2, "2", "2")),
        "3" | "digit3" => Some((Code::Digit3, "3", "3")),
        "4" | "digit4" => Some((Code::Digit4, "4", "4")),
        "5" | "digit5" => Some((Code::Digit5, "5", "5")),
        "6" | "digit6" => Some((Code::Digit6, "6", "6")),
        "7" | "digit7" => Some((Code::Digit7, "7", "7")),
        "8" | "digit8" => Some((Code::Digit8, "8", "8")),
        "9" | "digit9" => Some((Code::Digit9, "9", "9")),
        "f1" => Some((Code::F1, "f1", "F1")),
        "f2" => Some((Code::F2, "f2", "F2")),
        "f3" => Some((Code::F3, "f3", "F3")),
        "f4" => Some((Code::F4, "f4", "F4")),
        "f5" => Some((Code::F5, "f5", "F5")),
        "f6" => Some((Code::F6, "f6", "F6")),
        "f7" => Some((Code::F7, "f7", "F7")),
        "f8" => Some((Code::F8, "f8", "F8")),
        "f9" => Some((Code::F9, "f9", "F9")),
        "f10" => Some((Code::F10, "f10", "F10")),
        "f11" => Some((Code::F11, "f11", "F11")),
        "f12" => Some((Code::F12, "f12", "F12")),
        _ => None,
    }
}

/// 按优先级依次尝试注册全局快捷键（优先恢复用户已保存的偏好，其次自动绕开冲突组合）
fn register_default_shortcut(app: &AppHandle) -> Option<(String, String)> {
    let default_candidates: &[&str] = if cfg!(target_os = "macos") {
        &[
            "alt+space",
            "alt+shift+space",
            "ctrl+shift+space",
            "super+shift+space",
            "alt+f",
            "alt+q",
        ]
    } else {
        &[
            "alt+space",
            "alt+shift+space",
            "ctrl+shift+space",
            "ctrl+alt+space",
            "alt+f",
            "alt+q",
        ]
    };

    let mut candidates: Vec<String> = Vec::with_capacity(default_candidates.len() + 1);
    if let Some(saved) = load_saved_shortcut_preset() {
        candidates.push(saved);
    }
    for &preset in default_candidates {
        if !candidates.iter().any(|c| c == preset) {
            candidates.push(preset.to_string());
        }
    }

    for preset in candidates {
        if let Some((shortcut, label, canonical)) = parse_shortcut_spec(&preset) {
            match app.global_shortcut().register(shortcut) {
                Ok(()) => {
                    info!("已注册全局唤起快捷键: {label} ({canonical})");
                    return Some((canonical, label));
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
    {
        let state = app.state::<AppState>();
        if let Ok(mut guard) = state.tray_toggle_item.write() {
            *guard = Some(toggle_item.clone());
        };
    }
    let Ok(update_item) = MenuItemBuilder::with_id("check_update", "检查更新...").build(app) else {
        return;
    };
    let Ok(quit_item) = MenuItemBuilder::with_id("quit", "退出 FileX").build(app) else {
        return;
    };
    let Ok(menu) = MenuBuilder::new(app)
        .item(&toggle_item)
        .item(&update_item)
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
            "check_update" => {
                if let Some(window) = app.get_webview_window("main") {
                    show_main_window(app, &window);
                }
                let _ = app.emit("filex://open-update-check", ());
            }
            "quit" => {
                flush_snapshot_sync(app);
                app.exit(0);
            }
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

/// 自动发现 macOS/Linux 用户主目录下全部非隐藏、非系统敏感的用户目录（涵盖 Downloads/Desktop/Documents/code/Projects 等）
#[cfg(not(windows))]
fn discover_unix_home_roots(home: &Path) -> Vec<PathBuf> {
    const SKIP_HOME_DIRS: &[&str] = &["library", "applications", "public"];
    const PRIORITY_ORDER: &[&str] = &[
        "downloads",
        "desktop",
        "documents",
        "code",
        "projects",
        "workspace",
        "work",
        "dev",
        "pictures",
        "movies",
        "music",
    ];

    let mut dirs: Vec<(usize, String, PathBuf)> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(home) {
        for entry in entries.flatten() {
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if !ft.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let lower = name.to_ascii_lowercase();
            if SKIP_HOME_DIRS.contains(&lower.as_str()) {
                continue;
            }
            let rank = PRIORITY_ORDER
                .iter()
                .position(|p| *p == lower)
                .unwrap_or(PRIORITY_ORDER.len());
            dirs.push((rank, lower, entry.path()));
        }
    }

    dirs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let result: Vec<PathBuf> = dirs.into_iter().map(|(_, _, p)| p).collect();
    if result.is_empty() {
        vec![home.to_path_buf()]
    } else {
        result
    }
}

#[cfg(not(windows))]
fn friendly_unix_dir_label(name: &str) -> String {
    match name.to_ascii_lowercase().as_str() {
        "downloads" => "下载 (Downloads)".into(),
        "desktop" => "桌面 (Desktop)".into(),
        "documents" => "文稿 (Documents)".into(),
        "pictures" => "图片 (Pictures)".into(),
        "movies" => "影片 (Movies)".into(),
        "music" => "音乐 (Music)".into(),
        "code" => format!("代码 ({name})"),
        "projects" => format!("项目 ({name})"),
        "workspace" => format!("工作区 ({name})"),
        _ => name.to_string(),
    }
}

/// 第二阶段后台静默体积补全：
/// - 默认模式（`index_heavy_dirs = false`）：仅并行汇总 `node_modules` / `target` / `Pods` 等重型目录的精确总大小与计数，
///   写回目录节点本身，不将数百万碎文件灌入搜索树，兼顾磁盘空间分析精准度与极低内存占用；
/// - 完整展开模式（`index_heavy_dirs = true`）：按需展开重型依赖目录全部内部文件。
fn spawn_deep_index_refresh(app: AppHandle, roots: Vec<PathBuf>, generation: u64) {
    let expand_heavy = {
        let state = app.state::<AppState>();
        state.indexing_deep.store(true, Ordering::Relaxed);
        state.index_heavy_dirs.load(Ordering::Relaxed)
    };
    let _ = app.emit("filex://index-progress", true);

    tauri::async_runtime::spawn(async move {
        if !expand_heavy {
            let heavy_dirs = {
                let state = app.state::<AppState>();
                state
                    .index
                    .read()
                    .map(|g| g.collect_summarizable_heavy_dirs())
                    .unwrap_or_default()
            };

            let start = std::time::Instant::now();
            let summaries = if heavy_dirs.is_empty() {
                Vec::new()
            } else {
                tauri::async_runtime::spawn_blocking(move || {
                    summarize_heavy_dirs_parallel(&heavy_dirs)
                })
                .await
                .unwrap_or_default()
            };

            let state = app.state::<AppState>();
            if state.index_generation.load(Ordering::Relaxed) != generation {
                return;
            }

            let updated_stats = if let Ok(mut guard) = state.index.write() {
                for (dir, bytes, files, subdirs) in &summaries {
                    guard.update_dir_summary(dir, *bytes, *files, *subdirs);
                }
                guard.set_scanner_backend("parallel-walk-summary");
                Some(guard.stats())
            } else {
                None
            };

            if let Some(stats) = updated_stats {
                if let (Ok(idx_guard), Ok(mut apps_guard)) =
                    (state.index.read(), state.apps.write())
                {
                    enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                        idx_guard.get_by_path(dir).map(|n| n.effective_size())
                    });
                }
                info!(
                    "FileX 重型目录体积汇总完成: 汇总 {} 个依赖目录（耗时 {} ms），搜索树保持 {} 项低内存占用",
                    summaries.len(),
                    start.elapsed().as_millis(),
                    stats.total_entries
                );
                state.indexing_deep.store(false, Ordering::Relaxed);
                let _ = app.emit("filex://index-progress", false);
                let _ = app.emit("filex://index-ready", &stats);
                spawn_save_snapshot(app.clone());
            } else {
                state.indexing_deep.store(false, Ordering::Relaxed);
                let _ = app.emit("filex://index-progress", false);
            }
            return;
        }

        let deep_res =
            tauri::async_runtime::spawn_blocking(move || SmartScanner.scan_roots(&roots)).await;
        let state = app.state::<AppState>();

        // 若期间用户已手动切换新索引范围，则丢弃本轮过期深扫结果
        if state.index_generation.load(Ordering::Relaxed) != generation {
            return;
        }

        if let Ok(Ok(deep_index)) = deep_res {
            let stats = deep_index.stats();
            let watched_roots: Vec<PathBuf> = stats.roots.iter().map(PathBuf::from).collect();
            if let Ok(mut guard) = state.index.write() {
                *guard = deep_index;
            };
            sync_embedded_watcher(&app, watched_roots);
            if let (Ok(idx_guard), Ok(mut apps_guard)) = (state.index.read(), state.apps.write()) {
                enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                    idx_guard.get_by_path(dir).map(|n| n.effective_size())
                });
            }
            info!(
                "FileX 后台深度全展开完成: {} 项，耗时 {} ms",
                stats.total_entries, stats.scan_duration_ms
            );
            state.indexing_deep.store(false, Ordering::Relaxed);
            let _ = app.emit("filex://index-progress", false);
            let _ = app.emit("filex://index-ready", &stats);
            spawn_save_snapshot(app.clone());
        } else {
            state.indexing_deep.store(false, Ordering::Relaxed);
            let _ = app.emit("filex://index-progress", false);
        }
    });
}

/// 持久化快照辅助：后台零克隆直接持读锁写盘，不阻塞并发搜索
fn spawn_save_snapshot(app: AppHandle) {
    let state = app.state::<AppState>();
    if !state.persist_index_snapshot.load(Ordering::Relaxed)
        || state.service_connected.load(Ordering::Relaxed)
    {
        return;
    }
    let Some(path) = default_snapshot_path() else {
        return;
    };
    tauri::async_runtime::spawn(async move {
        let app_for_save = app.clone();
        let save_res = tauri::async_runtime::spawn_blocking(move || {
            let state = app_for_save.state::<AppState>();
            let guard = state.index.read().ok()?;
            if guard.nodes().is_empty() {
                return None;
            }
            match guard.save_snapshot(&path) {
                Ok(written) => Some((written, guard.stats().last_updated_unix_ms)),
                Err(err) => {
                    warn!("保存 FileX 持久化索引快照失败: {err}");
                    None
                }
            }
        })
        .await;

        if let Ok(Some((written, saved_ms))) = save_res {
            let state = app.state::<AppState>();
            state.snapshot_dirty.store(false, Ordering::Relaxed);
            state
                .snapshot_size_bytes
                .store(written, Ordering::Relaxed);
            state
                .snapshot_saved_unix_ms
                .store(saved_ms, Ordering::Relaxed);
            info!(
                "FileX 压缩索引快照已落盘: {:.2} MB",
                written as f64 / (1024.0 * 1024.0)
            );
        }
    });
}

/// 退出前同步刷盘（仅当启用持久化且索引发生增量变更时写入，约几十毫秒）
fn flush_snapshot_sync(app: &AppHandle) {
    let state = app.state::<AppState>();
    if !state.persist_index_snapshot.load(Ordering::Relaxed)
        || state.service_connected.load(Ordering::Relaxed)
        || !state.snapshot_dirty.load(Ordering::Relaxed)
    {
        return;
    }
    let Some(path) = default_snapshot_path() else {
        return;
    };
    if let Ok(guard) = state.index.read() {
        if !guard.nodes().is_empty() {
            if let Ok(written) = guard.save_snapshot(&path) {
                state.snapshot_dirty.store(false, Ordering::Relaxed);
                state
                    .snapshot_size_bytes
                    .store(written, Ordering::Relaxed);
                info!(
                    "退出前已保存 FileX 索引快照: {:.2} MB",
                    written as f64 / (1024.0 * 1024.0)
                );
            }
        }
    };
}

fn remove_snapshot_file(state: &AppState) {
    if let Some(path) = default_snapshot_path() {
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("bin.tmp"));
    }
    state.snapshot_dirty.store(false, Ordering::Relaxed);
    state.snapshot_size_bytes.store(0, Ordering::Relaxed);
    state.snapshot_saved_unix_ms.store(0, Ordering::Relaxed);
    state.loaded_from_snapshot.store(false, Ordering::Relaxed);
}

/// 快照秒开后的后台静默一致性校准：
/// 不清空、不缩小已秒载的完整索引，在后台完成一次静默重建与重型目录体积汇总后原子热替换并刷新快照，
/// 兼顾“冷启动 <200ms 秒搜”与“离线变更零幽灵文件”。
fn spawn_background_snapshot_reconcile(app: AppHandle, roots: Vec<PathBuf>) {
    let generation = {
        let state = app.state::<AppState>();
        state.index_generation.fetch_add(1, Ordering::Relaxed) + 1
    };

    tauri::async_runtime::spawn(async move {
        // 错开冷启动高峰期，确保用户刚唤起即可零抖动秒搜
        tokio::time::sleep(Duration::from_secs(2)).await;

        let (expand_heavy, need_summary) = {
            let state = app.state::<AppState>();
            if state.index_generation.load(Ordering::Relaxed) != generation
                || state.service_connected.load(Ordering::Relaxed)
            {
                return;
            }
            (
                state.index_heavy_dirs.load(Ordering::Relaxed),
                state.background_deep_index.load(Ordering::Relaxed),
            )
        };

        let scan_roots = roots.clone();
        let reconcile_res = tauri::async_runtime::spawn_blocking(move || {
            let mut idx = if expand_heavy {
                SmartScanner.scan_roots(&scan_roots)?
            } else {
                SmartScanner.scan_roots_fast(&scan_roots)?
            };
            if !expand_heavy
                && need_summary
                && idx.scanner_backend() == "parallel-walk-fast"
            {
                let heavy_dirs = idx.collect_summarizable_heavy_dirs();
                if !heavy_dirs.is_empty() {
                    let summaries = summarize_heavy_dirs_parallel(&heavy_dirs);
                    for (dir, bytes, files, subdirs) in summaries {
                        idx.update_dir_summary(&dir, bytes, files, subdirs);
                    }
                    idx.set_scanner_backend("parallel-walk-summary");
                }
            }
            Ok::<_, filex_core_index::IndexError>(idx)
        })
        .await;

        let state = app.state::<AppState>();
        if state.index_generation.load(Ordering::Relaxed) != generation
            || state.service_connected.load(Ordering::Relaxed)
        {
            return;
        }

        if let Ok(Ok(fresh_index)) = reconcile_res {
            let stats = fresh_index.stats();
            let watched_roots: Vec<PathBuf> = stats.roots.iter().map(PathBuf::from).collect();
            if let Ok(mut guard) = state.index.write() {
                *guard = fresh_index;
            }
            sync_embedded_watcher(&app, watched_roots);
            if let (Ok(idx_guard), Ok(mut apps_guard)) = (state.index.read(), state.apps.write()) {
                enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                    idx_guard.get_by_path(dir).map(|n| n.effective_size())
                });
            }
            info!(
                "FileX 快照后台静默校准完成: {} 项，耗时 {} ms",
                stats.total_entries, stats.scan_duration_ms
            );
            let _ = app.emit("filex://index-ready", &stats);
            spawn_save_snapshot(app.clone());
        }
    });
}

/// 定期将增量脏快照异步刷盘（每 5 分钟检查一次，无变更零写盘 IO）
fn spawn_periodic_snapshot_saver(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(300));
        interval.tick().await;
        loop {
            interval.tick().await;
            let should_save = {
                let state = app.state::<AppState>();
                state.persist_index_snapshot.load(Ordering::Relaxed)
                    && state.snapshot_dirty.load(Ordering::Relaxed)
                    && !state.service_connected.load(Ordering::Relaxed)
            };
            if should_save {
                spawn_save_snapshot(app.clone());
            }
        }
    });
}

/// 轻量首屏高频目录（不含整盘根路径，保证首次打开 0.5 秒内即可开搜）
fn quick_home_roots() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(&profile);
            let dirs: Vec<PathBuf> = [
                "Desktop",
                "Downloads",
                "Documents",
                "Pictures",
                "code",
                "Projects",
                "Workspace",
            ]
            .into_iter()
            .map(|sub| base.join(sub))
            .filter(|p| p.exists())
            .collect();
            if !dirs.is_empty() {
                return clean_and_dedup_roots(dirs);
            }
            return vec![base];
        }
        vec![PathBuf::from(r"C:\")]
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            return clean_and_dedup_roots(discover_unix_home_roots(Path::new(&home)));
        }
        if let Ok(cwd) = std::env::current_dir() {
            return vec![cwd];
        }
        vec![PathBuf::from("/")]
    }
}

/// 将本地磁盘按“数据盘优先、系统盘（C:\）殿后”排序，让非系统盘更快出现在后台静默索引结果中
fn ordered_local_volumes_for_bg() -> Vec<PathBuf> {
    #[allow(unused_mut)]
    let mut vols = discover_all_local_volume_roots();
    #[cfg(windows)]
    {
        let sys_drive = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".to_string())
            .to_lowercase();
        vols.sort_by_key(|p| {
            let s = p.to_string_lossy().to_lowercase();
            let is_sys = s.starts_with(&sys_drive);
            (if is_sys { 1u8 } else { 0u8 }, s)
        });
    }
    vols
}

fn normalize_compare_path(path: &Path) -> String {
    let raw = strip_windows_verbatim_prefix(path.to_path_buf())
        .to_string_lossy()
        .into_owned();
    #[cfg(windows)]
    {
        let mut s = raw.trim().replace('/', "\\").to_lowercase();
        while s.len() > 3 && s.ends_with('\\') {
            s.pop();
        }
        if s.len() == 2 && s.ends_with(':') {
            s.push('\\');
        }
        s
    }
    #[cfg(not(windows))]
    {
        let mut s = raw.trim().to_string();
        while s.len() > 1 && s.ends_with('/') {
            s.pop();
        }
        s
    }
}

fn is_path_under_any(path: &Path, ancestors: &[PathBuf]) -> bool {
    let p = normalize_compare_path(path);
    ancestors.iter().any(|anc| {
        let a = normalize_compare_path(anc);
        if p == a {
            return true;
        }
        #[cfg(windows)]
        {
            if a.ends_with('\\') {
                p.starts_with(&a)
            } else {
                p.starts_with(&format!("{a}\\"))
            }
        }
        #[cfg(not(windows))]
        {
            if a == "/" {
                p.starts_with('/')
            } else {
                p.starts_with(&format!("{a}/"))
            }
        }
    })
}

/// 三阶段无感渐进式后台静默建索：
/// - 第 1 阶段（<1s）：先扫用户高频目录立即可搜，不阻塞打开；
/// - 第 2 阶段（后台静默）：逐盘扫描全部本地磁盘（数据盘优先、系统盘殿后），每扫完一盘立即合并热更新；
/// - 第 3 阶段（后台静默）：如开启深度体积补全，最后补齐重型目录精确占用。
fn spawn_progressive_silent_index(app: AppHandle) {
    let generation = {
        let state = app.state::<AppState>();
        state.indexing_initial.store(true, Ordering::Relaxed);
        state.index_generation.fetch_add(1, Ordering::Relaxed) + 1
    };

    tauri::async_runtime::spawn(async move {
        // 第 1 阶段：优先快扫用户高频目录，秒级可用
        let home_roots = quick_home_roots();
        let home_roots_for_scan = home_roots.clone();
        let stage1_res = tauri::async_runtime::spawn_blocking(move || {
            let start = std::time::Instant::now();
            let scanner = ParallelWalkScanner::fast_search();
            let mut batches: Vec<(PathBuf, Vec<RawEntry>)> = Vec::new();
            let mut all_roots = Vec::new();
            let mut all_entries = Vec::new();
            for r in &home_roots_for_scan {
                if let Ok((norm, entries)) = scanner.scan_single_root_entries(r) {
                    all_roots.push(norm.clone());
                    all_entries.extend(entries.iter().cloned());
                    batches.push((norm, entries));
                }
            }
            let elapsed = start.elapsed().as_millis() as u64;
            let index = FileIndex::build_from_entries(
                all_roots,
                all_entries,
                "parallel-walk-fast",
                elapsed,
            );
            (index, batches)
        })
        .await;

        let home_batches = match stage1_res {
            Ok((stage1_index, batches)) => {
                let state = app.state::<AppState>();
                if state.index_generation.load(Ordering::Relaxed) != generation {
                    state.indexing_initial.store(false, Ordering::Relaxed);
                    set_bg_scan_status(&app, None);
                    return;
                }
                let stats = stage1_index.stats();
                let watched_roots: Vec<PathBuf> = stats.roots.iter().map(PathBuf::from).collect();
                if let Ok(mut guard) = state.index.write() {
                    *guard = stage1_index;
                };
                sync_embedded_watcher(&app, watched_roots);
                if let (Ok(idx_guard), Ok(mut apps_guard)) =
                    (state.index.read(), state.apps.write())
                {
                    enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                        idx_guard.get_by_path(dir).map(|n| n.effective_size())
                    });
                }
                state.indexing_initial.store(false, Ordering::Relaxed);
                info!(
                    "FileX 第 1 阶段高频目录秒搜就绪: {} 项，耗时 {} ms",
                    stats.total_entries, stats.scan_duration_ms
                );
                let _ = app.emit("filex://index-ready", &stats);
                batches
            }
            Err(err) => {
                warn!("FileX 第 1 阶段高频目录扫描异常: {err}");
                let state = app.state::<AppState>();
                state.indexing_initial.store(false, Ordering::Relaxed);
                Vec::new()
            }
        };

        // 第 2 阶段：后台静默逐盘扩展至全部本地磁盘（先数据盘后系统盘）
        let ordered_vols = ordered_local_volumes_for_bg();
        if ordered_vols.is_empty() {
            set_bg_scan_status(&app, None);
            return;
        }

        // 若进程本身具备管理员权限且全部是 NTFS 盘，直读 $MFT 一次性秒级全盘就绪
        #[cfg(windows)]
        {
            let all_ntfs = ordered_vols
                .iter()
                .all(|r| filex_core_index::scanner::ntfs_win::is_ntfs_volume_root(r));
            if all_ntfs {
                let mft_vols = ordered_vols.clone();
                if let Ok(Ok(mft_index)) = tauri::async_runtime::spawn_blocking(move || {
                    filex_core_index::scanner::NtfsMftScanner::default().scan_roots(&mft_vols)
                })
                .await
                {
                    let state = app.state::<AppState>();
                    if state.index_generation.load(Ordering::Relaxed) != generation {
                        set_bg_scan_status(&app, None);
                        return;
                    }
                    let stats = mft_index.stats();
                    if let Ok(mut guard) = state.index.write() {
                        *guard = mft_index;
                    };
                    if let Ok(mut guard) = state.configured_roots.write() {
                        *guard = ordered_vols;
                    };
                    if let (Ok(idx_guard), Ok(mut apps_guard)) =
                        (state.index.read(), state.apps.write())
                    {
                        enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                            idx_guard.get_by_path(dir).map(|n| n.effective_size())
                        });
                    }
                    set_bg_scan_status(&app, None);
                    info!(
                        "FileX 后台 NTFS $MFT 全盘索引就绪: {} 项，耗时 {} ms",
                        stats.total_entries, stats.scan_duration_ms
                    );
                    let _ = app.emit("filex://index-ready", &stats);
                    return;
                }
            }
        }

        let pending_vols: Vec<PathBuf> = ordered_vols
            .iter()
            .filter(|vol| {
                let vk = normalize_compare_path(vol);
                !home_batches
                    .iter()
                    .any(|(hr, _)| normalize_compare_path(hr) == vk)
            })
            .cloned()
            .collect();

        let total_vols = pending_vols.len();
        let mut completed_vols: Vec<(PathBuf, Vec<RawEntry>)> = Vec::with_capacity(total_vols);
        let stage2_start = std::time::Instant::now();

        for (idx, vol) in pending_vols.iter().enumerate() {
            {
                let state = app.state::<AppState>();
                if state.index_generation.load(Ordering::Relaxed) != generation {
                    set_bg_scan_status(&app, None);
                    return;
                }
            }

            set_bg_scan_status(
                &app,
                Some(format!(
                    "后台静默索引全盘 ({}/{})：{}",
                    idx + 1,
                    total_vols,
                    vol.display()
                )),
            );

            let vol_clone = vol.clone();
            let scan_one = tauri::async_runtime::spawn_blocking(move || {
                ParallelWalkScanner::fast_search().scan_single_root_entries(&vol_clone)
            })
            .await;

            {
                let state = app.state::<AppState>();
                if state.index_generation.load(Ordering::Relaxed) != generation {
                    set_bg_scan_status(&app, None);
                    return;
                }
            }

            if let Ok(Ok((norm_root, entries))) = scan_one {
                completed_vols.push((norm_root, entries));

                // 每扫完一个盘立即合并构建新索引并无感热替换，用户无需等待全部磁盘结束
                let completed_roots: Vec<PathBuf> =
                    completed_vols.iter().map(|(r, _)| r.clone()).collect();
                let mut merged_roots = completed_roots.clone();
                let mut merged_entries: Vec<RawEntry> = Vec::with_capacity(
                    completed_vols.iter().map(|(_, e)| e.len()).sum::<usize>() + 4096,
                );
                for (_, batch) in &completed_vols {
                    merged_entries.extend(batch.iter().cloned());
                }
                for (h_root, h_entries) in &home_batches {
                    if !is_path_under_any(h_root, &completed_roots) {
                        merged_roots.push(h_root.clone());
                        merged_entries.extend(h_entries.iter().cloned());
                    }
                }

                let elapsed_ms = stage2_start.elapsed().as_millis() as u64;
                let merged_index = tauri::async_runtime::spawn_blocking(move || {
                    FileIndex::build_from_entries(
                        merged_roots,
                        merged_entries,
                        "parallel-walk-fast",
                        elapsed_ms,
                    )
                })
                .await;

                if let Ok(new_index) = merged_index {
                    let state = app.state::<AppState>();
                    if state.index_generation.load(Ordering::Relaxed) != generation {
                        set_bg_scan_status(&app, None);
                        return;
                    }
                    let stats = new_index.stats();
                    let watched_roots: Vec<PathBuf> =
                        stats.roots.iter().map(PathBuf::from).collect();
                    if let Ok(mut guard) = state.index.write() {
                        *guard = new_index;
                    };
                    sync_embedded_watcher(&app, watched_roots);
                    if let Ok(mut guard) = state.configured_roots.write() {
                        *guard = stats.roots.iter().map(PathBuf::from).collect();
                    };
                    if let (Ok(idx_guard), Ok(mut apps_guard)) =
                        (state.index.read(), state.apps.write())
                    {
                        enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                            idx_guard.get_by_path(dir).map(|n| n.effective_size())
                        });
                    }
                    info!(
                        "FileX 后台静默索引进度 ({}/{}): 累计 {} 项",
                        idx + 1,
                        total_vols,
                        stats.total_entries
                    );
                    let _ = app.emit("filex://index-ready", &stats);
                }
            }
        }

        // 及时释放阶段性缓存，避免占用多余内存
        drop(home_batches);
        drop(completed_vols);
        set_bg_scan_status(&app, None);

        // 第 3 阶段：后台静默补全重型目录精确体积
        let should_deep = {
            let state = app.state::<AppState>();
            state.index_generation.load(Ordering::Relaxed) == generation
                && state.background_deep_index.load(Ordering::Relaxed)
        };
        if should_deep {
            spawn_deep_index_refresh(app.clone(), ordered_vols, generation);
        } else {
            spawn_save_snapshot(app.clone());
        }
    });
}

/// 后台静默扫描用户自定义目录（当用户关闭“自动静默索引全部磁盘”时使用）
fn spawn_background_custom_reindex(app: AppHandle, roots: Vec<PathBuf>) {
    let generation = {
        let state = app.state::<AppState>();
        state.indexing_initial.store(true, Ordering::Relaxed);
        state.index_generation.fetch_add(1, Ordering::Relaxed) + 1
    };

    tauri::async_runtime::spawn(async move {
        let fast_roots = roots.clone();
        let scan_res = tauri::async_runtime::spawn_blocking(move || {
            SmartScanner.scan_roots_fast(&fast_roots)
        })
        .await;

        let state = app.state::<AppState>();
        if state.index_generation.load(Ordering::Relaxed) != generation {
            state.indexing_initial.store(false, Ordering::Relaxed);
            return;
        }

        let mut need_deep_pass = false;
        match scan_res {
            Ok(Ok(index)) => {
                let stats = index.stats();
                let watched_roots: Vec<PathBuf> = stats.roots.iter().map(PathBuf::from).collect();
                need_deep_pass = stats.scanner_backend == "parallel-walk-fast"
                    && state.background_deep_index.load(Ordering::Relaxed);
                if let Ok(mut guard) = state.index.write() {
                    *guard = index;
                };
                sync_embedded_watcher(&app, watched_roots);
                if let (Ok(idx_guard), Ok(mut apps_guard)) =
                    (state.index.read(), state.apps.write())
                {
                    enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                        idx_guard.get_by_path(dir).map(|n| n.effective_size())
                    });
                }
                state.indexing_initial.store(false, Ordering::Relaxed);
                let _ = app.emit("filex://index-ready", &stats);
            }
            Ok(Err(err)) => {
                warn!("后台自定义目录建索失败: {err}");
                state.indexing_initial.store(false, Ordering::Relaxed);
            }
            Err(err) => {
                warn!("后台自定义目录建索任务异常: {err}");
                state.indexing_initial.store(false, Ordering::Relaxed);
            }
        }

        if need_deep_pass {
            spawn_deep_index_refresh(app.clone(), roots, generation);
        } else {
            spawn_save_snapshot(app.clone());
        }
    });
}

/// 同步或重建桌面端内置实时监听器（macOS 下直连原生 CoreServices FSEvents，目录未变时无缝复用现有流）
fn sync_embedded_watcher(app: &AppHandle, roots: Vec<PathBuf>) {
    #[cfg(target_os = "macos")]
    {
        let clean_roots = clean_and_dedup_roots(roots);
        if clean_roots.is_empty() {
            return;
        }
        let state = app.state::<AppState>();
        if state.service_connected.load(Ordering::Relaxed) {
            return;
        }

        let mut next_keys: Vec<String> = clean_roots
            .iter()
            .map(|p| {
                let canon = std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
                normalize_compare_path(&canon)
            })
            .collect();
        next_keys.sort();
        next_keys.dedup();

        // 若已处于活跃的 fsevents 监听且目标根目录集合未变，保留现有监听流与同步计数
        if let Ok(cur_status) = state.embedded_watcher_status.read() {
            if cur_status.active && cur_status.backend == "fsevents" {
                let mut cur_keys: Vec<String> = cur_status
                    .watched_roots
                    .iter()
                    .map(|r| normalize_compare_path(Path::new(r)))
                    .collect();
                cur_keys.sort();
                cur_keys.dedup();
                if cur_keys == next_keys {
                    return;
                }
            }
        }

        let app_handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let watcher_res =
                tauri::async_runtime::spawn_blocking(move || IncrementalWatcher::new(clean_roots))
                    .await;
            let Ok(watcher) = watcher_res else {
                return;
            };
            let status = watcher.status();
            let state = app_handle.state::<AppState>();
            if state.service_connected.load(Ordering::Relaxed) {
                return;
            }
            if let Ok(mut guard) = state.embedded_watcher.lock() {
                *guard = Some(watcher);
            }
            if let Ok(mut status_guard) = state.embedded_watcher_status.write() {
                *status_guard = status.clone();
            }
            info!(
                "FileX macOS 内置实时增量监听就绪: backend={}，监听 {} 个根目录",
                status.backend,
                status.watched_roots.len()
            );
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, roots);
    }
}

/// 启动 macOS 桌面端内置 FSEvents 增量同步循环（每 600ms 排空内核投递事件，空闲时零磁盘 IO）
#[cfg(target_os = "macos")]
fn spawn_embedded_watcher_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(600));
        loop {
            interval.tick().await;
            let state = app.state::<AppState>();
            if state.service_connected.load(Ordering::Relaxed) {
                if let Ok(mut guard) = state.embedded_watcher.lock() {
                    if guard.is_some() {
                        *guard = None;
                    }
                }
                continue;
            }

            let watcher_arc = Arc::clone(&state.embedded_watcher);
            let poll_res = tauri::async_runtime::spawn_blocking(move || {
                let mut guard = watcher_arc.lock().ok()?;
                let watcher = guard.as_mut()?;
                let events = watcher.poll_changes();
                if events.is_empty() {
                    return None;
                }
                let status = watcher.status();
                Some((events, status))
            })
            .await;

            let Some((events, latest_status)) = poll_res.ok().flatten() else {
                continue;
            };

            let mut applied = 0usize;
            let updated_stats = if let Ok(mut idx) = state.index.write() {
                for ev in events {
                    if idx.apply_change(ev) {
                        applied += 1;
                    }
                }
                if applied > 0 {
                    Some(idx.stats())
                } else {
                    None
                }
            } else {
                None
            };

            if let Ok(mut status_guard) = state.embedded_watcher_status.write() {
                *status_guard = latest_status;
            }

            // 仅在窗口当前可见时主动推送刷新，后台隐藏期间零 WebView 唤醒开销
            if let Some(stats) = updated_stats {
                state.snapshot_dirty.store(true, Ordering::Relaxed);
                let visible = app
                    .get_webview_window("main")
                    .and_then(|w| w.is_visible().ok())
                    .unwrap_or(false);
                if visible {
                    let _ = app.emit("filex://index-ready", &stats);
                }
            }
        }
    });
}

fn resolve_initial_roots(settings: &UserSettings) -> Vec<PathBuf> {
    if settings.index_all_volumes {
        let all = discover_all_local_volume_roots();
        if !all.is_empty() {
            return all;
        }
    }
    default_initial_roots()
}

fn default_initial_roots() -> Vec<PathBuf> {
    if let Some(saved) = load_saved_roots() {
        return saved;
    }

    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let base = PathBuf::from(&profile);
            let mut dirs: Vec<PathBuf> = [
                "Desktop",
                "Downloads",
                "Documents",
                "Pictures",
                "code",
                "Projects",
                "Workspace",
            ]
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
            return discover_unix_home_roots(&base);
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

    let mut builder = tauri::Builder::default();

    // 单例模式：必须作为首个插件注册，Windows/macOS/Linux 再次启动时直接唤起已有主窗口（静默自启参数除外）
    #[cfg(desktop)]
    {
        builder = builder
            .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
                let silent = args.iter().any(|a| a == "--silent" || a == "--autostart");
                if silent {
                    return;
                }
                info!("检测到重复启动实例，自动唤起已有 FileX 主窗口");
                if let Some(window) = app.get_webview_window("main") {
                    show_main_window(app, &window);
                }
            }))
            .plugin(tauri_plugin_autostart::init(
                MacosLauncher::LaunchAgent,
                Some(vec!["--silent"]),
            ));
    }

    builder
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
            #[cfg(desktop)]
            app.handle()
                .plugin(tauri_plugin_updater::Builder::new().build())?;

            // macOS 设为 Accessory 策略：不在 Dock 栏和 Cmd+Tab 中常显，纯后台菜单栏常驻
            #[cfg(target_os = "macos")]
            {
                let _ = app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            }

            let silent_launch = std::env::args().any(|a| a == "--silent" || a == "--autostart");
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_visible_on_all_workspaces(true);
                let state = app.state::<AppState>();
                if state.pinned.load(Ordering::Relaxed) {
                    let _ = window.set_always_on_top(true);
                }
                if silent_launch {
                    info!("FileX 以开机静默模式启动至后台托盘/菜单栏（未弹出主窗口）");
                } else {
                    show_main_window(app.handle(), &window);
                }
            }

            let active_shortcut = register_default_shortcut(app.handle());
            let active_label = active_shortcut.as_ref().map(|(_, label)| label.clone());
            {
                let state = app.state::<AppState>();
                if let Ok(mut guard) = state.active_shortcut.write() {
                    *guard = active_label.clone();
                };
                if let Ok(mut guard) = state.active_shortcut_preset.write() {
                    *guard = active_shortcut.map(|(preset, _)| preset);
                };
            }
            setup_system_tray(app.handle(), active_label.as_deref());

            // 并发预扫描本机已安装应用，确保全盘索引建索期间“应用直达”也能立即响应
            let apps_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Ok(mut apps) =
                    tauri::async_runtime::spawn_blocking(|| discover_installed_apps(None)).await
                {
                    let state = apps_handle.state::<AppState>();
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
                    let state = handle.state::<AppState>();
                    state.indexing_initial.store(false, Ordering::Relaxed);
                    if let Some(IpcResponse::Stats(stats)) =
                        state.try_ipc(IpcRequest::GetStats).await
                    {
                        let _ = handle.emit("filex://index-ready", &stats);
                    }
                    return;
                }

                let (use_progressive_all, persist_enabled, configured_roots) = {
                    let state = handle.state::<AppState>();
                    let roots = state
                        .configured_roots
                        .read()
                        .map(|g| g.clone())
                        .unwrap_or_else(|_| default_initial_roots());
                    (
                        state.index_all_volumes.load(Ordering::Relaxed),
                        state.persist_index_snapshot.load(Ordering::Relaxed),
                        roots,
                    )
                };

                // 优先尝试从本地 LZ4 压缩快照秒级冷启动（<200ms 立即可搜）
                if persist_enabled {
                    if let Some(snap_path) = default_snapshot_path() {
                        if snap_path.is_file() {
                            let snap_path_clone = snap_path.clone();
                            let loaded_res = tauri::async_runtime::spawn_blocking(move || {
                                FileIndex::load_snapshot(&snap_path_clone)
                            })
                            .await;
                            if let Ok(Ok(loaded)) = loaded_res {
                                let stats = loaded.index.stats();
                                let snap_roots: Vec<PathBuf> =
                                    loaded.index.roots().to_vec();
                                let roots_valid = !snap_roots.is_empty()
                                    && snap_roots.iter().any(|r| r.exists());
                                if stats.total_entries > 0 && roots_valid {
                                    let state = handle.state::<AppState>();
                                    if let Ok(mut guard) = state.index.write() {
                                        *guard = loaded.index;
                                    }
                                    if let Ok(mut guard) = state.configured_roots.write() {
                                        *guard = snap_roots.clone();
                                    }
                                    state.indexing_initial.store(false, Ordering::Relaxed);
                                    state.loaded_from_snapshot.store(true, Ordering::Relaxed);
                                    state
                                        .snapshot_size_bytes
                                        .store(loaded.file_size_bytes, Ordering::Relaxed);
                                    state
                                        .snapshot_saved_unix_ms
                                        .store(loaded.saved_unix_ms, Ordering::Relaxed);
                                    sync_embedded_watcher(&handle, snap_roots.clone());
                                    if let (Ok(idx_guard), Ok(mut apps_guard)) =
                                        (state.index.read(), state.apps.write())
                                    {
                                        enrich_apps_with_size_lookup(&mut apps_guard, |dir| {
                                            idx_guard.get_by_path(dir).map(|n| n.effective_size())
                                        });
                                    }
                                    info!(
                                        "FileX 本地快照冷启动秒载就绪: {} 项（{:.2} MB），耗时 {} ms",
                                        stats.total_entries,
                                        loaded.file_size_bytes as f64 / (1024.0 * 1024.0),
                                        loaded.load_duration_ms
                                    );
                                    let _ = handle.emit("filex://index-ready", &stats);

                                    let reconcile_roots = if use_progressive_all {
                                        let vols = ordered_local_volumes_for_bg();
                                        if vols.is_empty() {
                                            snap_roots
                                        } else {
                                            vols
                                        }
                                    } else {
                                        configured_roots
                                    };
                                    spawn_background_snapshot_reconcile(
                                        handle.clone(),
                                        reconcile_roots,
                                    );
                                    return;
                                }
                            }
                        }
                    }
                }

                if use_progressive_all {
                    info!("未命中本地快照，启动三阶段无感后台静默建索（高频目录秒开 -> 逐盘静默扩展 -> 重型目录体积汇总）");
                    spawn_progressive_silent_index(handle.clone());
                } else {
                    info!("未命中本地快照，按自定义范围启动后台静默建索");
                    spawn_background_custom_reindex(handle.clone(), configured_roots);
                }
            });

            // macOS 桌面端启动内置 FSEvents 实时增量同步循环（内置引擎直接感知文件增删改，免装独立服务）
            #[cfg(target_os = "macos")]
            spawn_embedded_watcher_loop(app.handle().clone());

            // 定期将增量变更后的内存索引异步刷盘，确保下次重启零重扫秒开
            spawn_periodic_snapshot_saver(app.handle().clone());

            // 启动 4 秒后静默检查一次新版本（无感不打扰，发现新版本时在前端浮现一键更新入口）
            let update_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(Duration::from_secs(4)).await;
                let Ok(updater) = update_handle.updater() else {
                    return;
                };
                match updater.check().await {
                    Ok(Some(update)) => {
                        let info = UpdateInfo {
                            current_version: update_handle.package_info().version.to_string(),
                            available: true,
                            latest_version: Some(update.version.clone()),
                            notes: update.body.clone(),
                            pub_date: update.date.map(|d| d.to_string()),
                        };
                        info!("发现 FileX 新版本: v{}", update.version);
                        let _ = update_handle.emit("filex://update-available", &info);
                    }
                    Ok(None) => {}
                    Err(err) => {
                        warn!("启动静默检查更新跳过: {err}");
                    }
                }
            });

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_runtime_status,
            check_for_update,
            download_and_install_update,
            reconnect_service,
            install_background_service,
            uninstall_background_service,
            set_window_pin,
            set_auto_hide_on_blur,
            set_autostart,
            set_index_preferences,
            open_config_dir,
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
