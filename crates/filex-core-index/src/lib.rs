pub mod frecency;
pub mod ntfs_parser;
pub mod scanner;
pub mod search;
pub mod snapshot;
pub mod space_killers;
pub mod storage;
pub mod tree;
pub mod watcher;

use std::path::PathBuf;
use thiserror::Error;

pub use frecency::FrecencyStore;
pub use scanner::{
    compute_dir_summary, is_heavy_pruned_dir_name, strip_windows_verbatim_prefix,
    summarize_heavy_dirs_parallel, ParallelWalkScanner, SmartScanner, VolumeScanner,
};
pub use search::{parse_query, ParsedQuery, SizeConstraint};
pub use snapshot::{default_snapshot_path, LoadedSnapshot};
pub use space_killers::analyze_space_killers;
pub use storage::{inspect_storage, list_disk_volumes};
pub use tree::{FileIndex, FileNode, FsChangeEvent, RawEntry};
pub use watcher::IncrementalWatcher;

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("目标路径不存在: {0}")]
    PathNotFound(PathBuf),
    #[error("没有足够权限读取卷 {path}（需要管理员权限或通过 FileX 后台服务运行）: {reason}")]
    PermissionDenied { path: PathBuf, reason: String },
    #[error("文件系统 IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("NTFS 扫描失败: {0}")]
    Ntfs(String),
}
