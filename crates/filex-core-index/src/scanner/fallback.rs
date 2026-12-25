use std::path::{Path, PathBuf};
use std::time::{Instant, UNIX_EPOCH};

use filex_protocol::EntryKind;
use jwalk::WalkDir;

use crate::scanner::VolumeScanner;
use crate::tree::{FileIndex, RawEntry};
use crate::IndexError;

/// 通用多线程目录扫描器
///
/// 适用场景：
/// 1. Windows 上的非 NTFS 分区（FAT32 / exFAT / SMB 网络共享盘）或无管理员权限降级模式
/// 2. macOS / Linux 本地开发调试与全功能验证
#[derive(Debug, Clone)]
pub struct ParallelWalkScanner {
    pub skip_hidden: bool,
    pub max_depth: Option<usize>,
}

impl Default for ParallelWalkScanner {
    fn default() -> Self {
        Self {
            skip_hidden: false,
            max_depth: None,
        }
    }
}

impl VolumeScanner for ParallelWalkScanner {
    fn backend_name(&self) -> &'static str {
        "parallel-walk"
    }

    fn scan_roots(&self, roots: &[PathBuf]) -> Result<FileIndex, IndexError> {
        let start = Instant::now();
        let mut canonical_roots = Vec::with_capacity(roots.len());
        let mut entries = Vec::with_capacity(16_384);

        for root in roots {
            if !root.exists() {
                tracing::warn!("跳过不存在的索引目录: {}", root.display());
                continue;
            }
            let normalized = normalize_root(root);
            canonical_roots.push(normalized.clone());

            let mut walker = WalkDir::new(&normalized)
                .skip_hidden(self.skip_hidden)
                .follow_links(false);
            if let Some(depth) = self.max_depth {
                walker = walker.max_depth(depth);
            }

            for item in walker {
                let Ok(entry) = item else {
                    continue;
                };
                let path = entry.path();
                let is_root = path == normalized;
                let file_type = entry.file_type();
                let kind = if file_type.is_symlink() {
                    EntryKind::Symlink
                } else if file_type.is_dir() {
                    EntryKind::Directory
                } else {
                    EntryKind::File
                };

                let (own_size, modified_unix_ms) = match entry.metadata() {
                    Ok(meta) => {
                        let size = if kind == EntryKind::File {
                            meta.len()
                        } else {
                            0
                        };
                        let modified = meta
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as i64);
                        (size, modified)
                    }
                    Err(_) => (0, None),
                };

                let name = if is_root {
                    normalized.to_string_lossy().into_owned()
                } else {
                    entry.file_name().to_string_lossy().into_owned()
                };

                let parent_path = if is_root {
                    None
                } else {
                    path.parent().map(Path::to_path_buf)
                };

                entries.push(RawEntry {
                    path,
                    parent_path,
                    name,
                    kind,
                    own_size,
                    modified_unix_ms,
                });
            }
        }

        if canonical_roots.is_empty() {
            if let Some(first) = roots.first() {
                return Err(IndexError::PathNotFound(first.clone()));
            }
        }

        let elapsed_ms = start.elapsed().as_millis() as u64;
        Ok(FileIndex::build_from_entries(
            canonical_roots,
            entries,
            self.backend_name(),
            elapsed_ms,
        ))
    }
}

fn normalize_root(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
