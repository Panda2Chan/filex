mod fallback;
#[cfg(windows)]
pub mod ntfs_win;

use std::path::PathBuf;

pub use fallback::{
    compute_dir_summary, is_heavy_pruned_dir_name, strip_windows_verbatim_prefix,
    summarize_heavy_dirs_parallel, ParallelWalkScanner,
};
#[cfg(target_os = "macos")]
pub(crate) use fallback::ALWAYS_PRUNE_DIR_NAMES;
#[cfg(windows)]
pub use ntfs_win::NtfsMftScanner;

use crate::{FileIndex, IndexError};

/// 卷/目录扫描器统一抽象
pub trait VolumeScanner: Send + Sync {
    fn backend_name(&self) -> &'static str;
    fn scan_roots(&self, roots: &[PathBuf]) -> Result<FileIndex, IndexError>;
}

/// 智能扫描路由器：
/// - Windows NTFS 盘符优先走底层 MFT 扫描（权限不足或非 NTFS 卷自动降级为多线程目录遍历）
/// - macOS / Linux / FAT32 / 网络共享盘直接走 `ParallelWalkScanner`
#[derive(Debug, Default)]
pub struct SmartScanner;

impl VolumeScanner for SmartScanner {
    fn backend_name(&self) -> &'static str {
        #[cfg(windows)]
        {
            "smart-ntfs-or-walk"
        }
        #[cfg(not(windows))]
        {
            "parallel-walk"
        }
    }

    fn scan_roots(&self, roots: &[PathBuf]) -> Result<FileIndex, IndexError> {
        #[cfg(windows)]
        {
            let all_ntfs_volume_roots = !roots.is_empty()
                && roots.iter().all(|r| ntfs_win::is_ntfs_volume_root(r));
            if all_ntfs_volume_roots {
                match NtfsMftScanner::default().scan_roots(roots) {
                    Ok(index) => return Ok(index),
                    Err(err) => {
                        tracing::warn!(
                            "NTFS MFT 直读不可用（{}），自动降级为多线程目录扫描",
                            err
                        );
                    }
                }
            }
        }

        ParallelWalkScanner::default().scan_roots(roots)
    }
}

impl SmartScanner {
    /// 第一阶段首秒快速建索：
    /// - Windows NTFS 整卷优先直读 `$MFT`（本身即秒级全量，无需二次扫描）
    /// - macOS / Linux / 非 NTFS 目录采用 `ParallelWalkScanner::fast_search()` 剪枝模式，秒级返回可搜索引
    pub fn scan_roots_fast(&self, roots: &[PathBuf]) -> Result<FileIndex, IndexError> {
        #[cfg(windows)]
        {
            let all_ntfs_volume_roots = !roots.is_empty()
                && roots.iter().all(|r| ntfs_win::is_ntfs_volume_root(r));
            if all_ntfs_volume_roots {
                match NtfsMftScanner::default().scan_roots(roots) {
                    Ok(index) => return Ok(index),
                    Err(err) => {
                        tracing::warn!(
                            "NTFS MFT 直读不可用（{}），快速首扫降级为剪枝目录遍历",
                            err
                        );
                    }
                }
            }
        }

        ParallelWalkScanner::fast_search().scan_roots(roots)
    }
}
