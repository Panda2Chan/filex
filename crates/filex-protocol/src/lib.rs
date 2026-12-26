use serde::{Deserialize, Serialize};

/// 索引节点类型
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EntryKind {
    File,
    Directory,
    Symlink,
}

/// 排序方式
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    #[default]
    Relevance,
    SizeDesc,
    SizeAsc,
    ModifiedDesc,
    NameAsc,
}

/// 搜索请求参数（支持内联过滤语法，例如 `ext:exe size:>20mb type:file`）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchQuery {
    pub raw: String,
    #[serde(default = "default_limit")]
    pub limit: usize,
    #[serde(default)]
    pub sort_by: SortBy,
}

fn default_limit() -> usize {
    80
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            raw: String::new(),
            limit: default_limit(),
            sort_by: SortBy::Relevance,
        }
    }
}

/// 单条搜索命中结果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHit {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub parent_path: String,
    pub kind: EntryKind,
    /// 文件为自身大小；目录为递归聚合后的总大小（字节）
    pub size: u64,
    pub direct_children: u32,
    pub descendant_count: u64,
    pub modified_unix_ms: Option<i64>,
    pub extension: Option<String>,
    pub score: u32,
    /// 当前节点在父目录总大小中的占比（0.0 ~ 1.0）
    pub parent_size_ratio: f32,
}

/// 搜索响应
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResponse {
    pub hits: Vec<SearchHit>,
    pub total_matched: usize,
    pub elapsed_us: u64,
    pub indexed_entries: usize,
}

/// 引擎索引统计快照
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IndexStats {
    pub roots: Vec<String>,
    /// 当前使用的扫描后端标识（如 `ntfs-mft` 或 `parallel-walk`）
    pub scanner_backend: String,
    pub total_entries: usize,
    pub total_files: usize,
    pub total_dirs: usize,
    pub total_size: u64,
    pub scan_duration_ms: u64,
    pub last_updated_unix_ms: i64,
}

/// 磁盘分区 / 卷概览
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskVolumeInfo {
    pub name: String,
    pub mount_point: String,
    pub file_system: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
}

/// 磁盘/目录占用分析中的子节点
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageNode {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub kind: EntryKind,
    pub size: u64,
    pub share_of_parent: f32,
    pub file_count: u64,
    pub dir_count: u64,
}

/// 某目录或根视图的占用分析快照
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StorageOverview {
    pub current_path: String,
    pub parent_path: Option<String>,
    pub total_size: u64,
    pub children: Vec<StorageNode>,
    pub disks: Vec<DiskVolumeInfo>,
}

/// 应用关键文件角色
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppKeyFileRole {
    Executable,
    Uninstaller,
    InstallDir,
    DataDir,
    Shortcut,
}

/// 单个应用的关键文件条目
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppKeyFile {
    pub role: AppKeyFileRole,
    pub label: String,
    pub path: String,
    pub size: Option<u64>,
    pub exists: bool,
    pub command_args: Option<String>,
}

/// 应用解剖信息（聚合启动程序、卸载入口、静默卸载、注册表路径、安装目录与数据目录）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledApp {
    pub id: String,
    pub name: String,
    pub publisher: Option<String>,
    pub version: Option<String>,
    #[serde(default)]
    pub install_date: Option<String>,
    pub install_location: Option<String>,
    pub executable_path: Option<String>,
    pub uninstall_command: Option<String>,
    #[serde(default)]
    pub quiet_uninstall_command: Option<String>,
    pub uninstaller_path: Option<String>,
    #[serde(default)]
    pub registry_key_path: Option<String>,
    pub install_size: Option<u64>,
    #[serde(default)]
    pub is_portable: bool,
    #[serde(default)]
    pub has_uninstaller: bool,
    pub source: String,
    pub key_files: Vec<AppKeyFile>,
}

/// 右侧实时文件预览载荷（支持高清图片 Base64 与超大文本安全截断）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FilePreview {
    pub path: String,
    /// `"text"` | `"image"` | `"binary"` | `"directory"`
    pub kind: String,
    pub language: Option<String>,
    pub content: String,
    pub truncated: bool,
    pub total_bytes: u64,
    pub line_count: usize,
}

/// 常见可评估清理的缓存/构建黑洞目录
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CacheHotspot {
    pub id: u64,
    pub name: String,
    pub path: String,
    pub category: String,
    pub size: u64,
    pub file_count: u64,
}

/// 重复大文件组中的单个文件成员
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateFileItem {
    pub path: String,
    pub name: String,
    pub parent_path: String,
    pub modified_unix_ms: Option<i64>,
}

/// 经 SHA-256 精确验证字节完全一致的重复大文件组
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub hash_prefix: String,
    pub size: u64,
    /// 若仅保留 1 份可释放的冗余字节数：`size * (files.len() - 1)`
    pub wasted_bytes: u64,
    pub files: Vec<DuplicateFileItem>,
}

/// 隐形空间杀手综合分析报告（Top 大文件 + 缓存黑洞 + 重复大文件）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpaceKillersReport {
    pub largest_files: Vec<StorageNode>,
    pub cache_hotspots: Vec<CacheHotspot>,
    pub duplicate_groups: Vec<DuplicateGroup>,
    pub total_cache_bytes: u64,
    pub total_duplicate_wasted_bytes: u64,
    pub scanned_candidates: usize,
    pub elapsed_ms: u64,
}

/// 实时变更监听器状态快照
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WatcherStatus {
    pub active: bool,
    /// 当前监听后端（`usn-journal` / `poll-delta` / `inactive`）
    pub backend: String,
    pub watched_roots: Vec<String>,
    pub events_applied: u64,
    pub last_event_unix_ms: Option<i64>,
}

/// 面向后续插件/动作生态的统一动作协议
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Open,
    RevealInFolder,
    RunAsAdmin,
    Uninstall,
    CopyPath,
    InspectStorage,
    CopyText,
    SwitchView,
    Reindex,
    TogglePin,
    InspectApp,
}

/// 扩展 Provider 产出的统一快捷命令条目（计算器 / 快捷指令 / 应用直达 / 未来第三方插件）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandItem {
    pub id: String,
    pub provider: String,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub action_kind: ActionKind,
    pub action_target: String,
    pub copy_text: Option<String>,
    pub score: u32,
}

/// Windows Service <-> Desktop UI IPC 请求协议（Named Pipe / Unix Socket）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    GetStats,
    GetWatcherStatus,
    Search(SearchQuery),
    InspectStorage { path: Option<String>, limit: usize },
    Reindex { roots: Vec<String> },
    ListApps { query: Option<String> },
}

/// Windows Service <-> Desktop UI IPC 响应协议
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong { version: String },
    Stats(IndexStats),
    WatcherStatus(WatcherStatus),
    Search(SearchResponse),
    Storage(StorageOverview),
    Apps { apps: Vec<InstalledApp> },
    Error { message: String },
}

/// 字节数人类可读格式化工具（1024 进制）
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64;
    let mut unit_idx = 0usize;
    while value >= 1024.0 && unit_idx < UNITS.len() - 1 {
        value /= 1024.0;
        unit_idx += 1;
    }
    if value >= 100.0 {
        format!("{value:.0} {}", UNITS[unit_idx])
    } else if value >= 10.0 {
        format!("{value:.1} {}", UNITS[unit_idx])
    } else {
        format!("{value:.2} {}", UNITS[unit_idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_bytes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.50 KB");
        assert_eq!(format_bytes(15 * 1024 * 1024), "15.0 MB");
        assert_eq!(format_bytes(256 * 1024 * 1024 * 1024), "256 GB");
    }

    #[test]
    fn ipc_response_all_variants_roundtrip_json() {
        let samples = vec![
            IpcResponse::Pong {
                version: "0.2.0".into(),
            },
            IpcResponse::Stats(IndexStats {
                roots: vec![r"C:\".into()],
                scanner_backend: "ntfs-mft-direct".into(),
                total_entries: 10,
                total_files: 8,
                total_dirs: 2,
                total_size: 4096,
                scan_duration_ms: 12,
                last_updated_unix_ms: 1_700_000_000_000,
            }),
            IpcResponse::WatcherStatus(WatcherStatus::default()),
            IpcResponse::Search(SearchResponse {
                hits: Vec::new(),
                total_matched: 0,
                elapsed_us: 100,
                indexed_entries: 10,
            }),
            IpcResponse::Storage(StorageOverview {
                current_path: r"C:\".into(),
                parent_path: None,
                total_size: 4096,
                children: Vec::new(),
                disks: Vec::new(),
            }),
            IpcResponse::Apps {
                apps: vec![InstalledApp {
                    id: "test:filex".into(),
                    name: "FileX".into(),
                    publisher: Some("PanChan".into()),
                    version: Some("0.2.0".into()),
                    install_date: None,
                    install_location: Some(r"E:\filex".into()),
                    executable_path: Some(r"E:\filex\filex-desktop.exe".into()),
                    uninstall_command: None,
                    quiet_uninstall_command: None,
                    uninstaller_path: None,
                    registry_key_path: None,
                    install_size: Some(1024),
                    is_portable: false,
                    has_uninstaller: false,
                    source: "test".into(),
                    key_files: Vec::new(),
                }],
            },
            IpcResponse::Error {
                message: "boom".into(),
            },
        ];

        for resp in samples {
            let encoded = serde_json::to_string(&resp)
                .unwrap_or_else(|e| panic!("failed to serialize IpcResponse {resp:?}: {e}"));
            let decoded: IpcResponse = serde_json::from_str(&encoded)
                .unwrap_or_else(|e| panic!("failed to deserialize IpcResponse {encoded}: {e}"));
            match (resp, decoded) {
                (IpcResponse::Apps { apps: a }, IpcResponse::Apps { apps: b }) => {
                    assert_eq!(a.len(), b.len());
                    assert_eq!(a[0].name, b[0].name);
                }
                _ => {}
            }
        }
    }
}
