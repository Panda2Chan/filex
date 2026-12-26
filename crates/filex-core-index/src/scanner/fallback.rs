use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Instant, UNIX_EPOCH};

use filex_protocol::EntryKind;
use jwalk::WalkDir;

use crate::scanner::VolumeScanner;
use crate::tree::{FileIndex, RawEntry};
use crate::IndexError;

/// 永久跳过递归展开的内部碎片目录（保留目录节点本身，避免陷入百万级哈希对象或系统废纸篓）
pub const ALWAYS_PRUNE_DIR_NAMES: &[&str] = &[
    ".git",
    ".svn",
    ".hg",
    ".pnpm-store",
    ".trash",
    "$recycle.bin",
    "system volume information",
    ".spotlight-v100",
    ".fseventsd",
    ".temporaryitems",
    "coresimulator",
    "deriveddata",
];

/// 第一阶段首秒快速检索时暂缓展开的重型依赖/构建/系统组件目录（目录节点保留可搜，第二阶段后台补全精确体积）
pub const FAST_SEARCH_EXTRA_PRUNE_DIR_NAMES: &[&str] = &[
    "node_modules",
    "target",
    ".next",
    ".nuxt",
    ".turbo",
    ".cache",
    ".venv",
    "venv",
    "__pycache__",
    "pods",
    ".gradle",
    ".yarn",
    ".parcel-cache",
    ".svelte-kit",
    ".output",
    "winsxs",
    "softwaredistribution",
];

/// 判断小写目录名是否属于第一阶段剪枝的重型依赖/构建目录（默认仅汇总其总大小而不展开碎文件）
#[inline]
pub fn is_heavy_pruned_dir_name(name_lower: &str) -> bool {
    FAST_SEARCH_EXTRA_PRUNE_DIR_NAMES.contains(&name_lower)
}

/// 极速轻量统计指定目录的总字节数、文件数与子目录数（零节点树分配，仅累加元数据）
///
/// 用于为 `node_modules` / `target` / `Pods` 等重型目录补齐精确总占用，
/// 同时避免把数百万内部碎文件灌入搜索树导致内存暴涨。
pub fn compute_dir_summary(dir: &Path) -> (u64, u32, u32) {
    if !dir.exists() {
        return (0, 0, 0);
    }
    let prune_set: Arc<HashSet<&'static str>> =
        Arc::new(ALWAYS_PRUNE_DIR_NAMES.iter().copied().collect());
    let prune_for_walk = Arc::clone(&prune_set);

    let mut total_bytes = 0u64;
    let mut total_files = 0u32;
    let mut total_dirs = 0u32;

    let walker = WalkDir::new(dir)
        .skip_hidden(false)
        .follow_links(false)
        .process_read_dir(move |_depth, _path, _state, children| {
            for child_res in children.iter_mut() {
                if let Ok(child) = child_res {
                    if child.file_type.is_dir() {
                        if let Some(name) = child.file_name.to_str() {
                            if prune_for_walk.contains(name.to_ascii_lowercase().as_str()) {
                                child.read_children_path = None;
                            }
                        }
                    }
                }
            }
        });

    for item in walker {
        let Ok(entry) = item else {
            continue;
        };
        if entry.path() == dir {
            continue;
        }
        let ft = entry.file_type();
        if ft.is_dir() {
            total_dirs = total_dirs.saturating_add(1);
        } else {
            total_files = total_files.saturating_add(1);
            if let Ok(meta) = entry.metadata() {
                total_bytes = total_bytes.saturating_add(meta.len());
            }
        }
    }

    (total_bytes, total_files, total_dirs)
}

/// 并行计算一批重型目录的精确总大小与条目计数
pub fn summarize_heavy_dirs_parallel(dirs: &[PathBuf]) -> Vec<(PathBuf, u64, u32, u32)> {
    use rayon::prelude::*;
    dirs.par_iter()
        .map(|d| {
            let (bytes, files, subdirs) = compute_dir_summary(d);
            (d.clone(), bytes, files, subdirs)
        })
        .collect()
}

/// 通用多线程目录扫描器
///
/// 适用场景：
/// 1. Windows 上的非 NTFS 分区（FAT32 / exFAT / SMB 网络共享盘）或无管理员权限降级模式
/// 2. macOS / Linux 本地全用户目录索引与两阶段渐进式扫描
#[derive(Debug, Clone)]
pub struct ParallelWalkScanner {
    pub skip_hidden: bool,
    pub max_depth: Option<usize>,
    /// 命中这些小写目录名时保留目录本身，但不再向下递归展开子文件
    pub prune_dir_names: Vec<String>,
    fast_mode: bool,
}

impl Default for ParallelWalkScanner {
    fn default() -> Self {
        Self {
            skip_hidden: false,
            max_depth: None,
            prune_dir_names: ALWAYS_PRUNE_DIR_NAMES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            fast_mode: false,
        }
    }
}

impl ParallelWalkScanner {
    /// 第一阶段极速检索扫描器：暂缓展开 `node_modules` / `target` 等重型依赖目录内部，秒级产出全量项目与文件索引
    pub fn fast_search() -> Self {
        let mut prune_dir_names: Vec<String> = ALWAYS_PRUNE_DIR_NAMES
            .iter()
            .chain(FAST_SEARCH_EXTRA_PRUNE_DIR_NAMES.iter())
            .map(|s| (*s).to_string())
            .collect();
        prune_dir_names.sort();
        prune_dir_names.dedup();
        Self {
            skip_hidden: false,
            max_depth: None,
            prune_dir_names,
            fast_mode: true,
        }
    }
    /// 扫描单个根目录并返回原始条目，便于桌面端逐盘后台静默扫描与增量合并
    pub fn scan_single_root_entries(
        &self,
        root: &Path,
    ) -> Result<(PathBuf, Vec<RawEntry>), IndexError> {
        if !root.exists() {
            return Err(IndexError::PathNotFound(root.to_path_buf()));
        }
        let normalized = normalize_root(root);
        let mut entries = Vec::with_capacity(8_192);
        let prune_set: Arc<HashSet<String>> = Arc::new(
            self.prune_dir_names
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect(),
        );
        self.collect_root_entries(&normalized, &prune_set, &mut entries);
        Ok((normalized, entries))
    }

    fn collect_root_entries(
        &self,
        normalized: &Path,
        prune_set: &Arc<HashSet<String>>,
        entries: &mut Vec<RawEntry>,
    ) {
        let prune_for_walk = Arc::clone(prune_set);
        let mut walker = WalkDir::new(normalized)
            .skip_hidden(self.skip_hidden)
            .follow_links(false)
            .process_read_dir(move |_depth, _path, _read_dir_state, children| {
                if prune_for_walk.is_empty() {
                    return;
                }
                for child_res in children.iter_mut() {
                    if let Ok(child) = child_res {
                        if child.file_type.is_dir() {
                            if let Some(name) = child.file_name.to_str() {
                                if prune_for_walk.contains(&name.to_ascii_lowercase()) {
                                    // 保留目录节点本身可搜，但不深入展开内部海量依赖/哈希碎文件
                                    child.read_children_path = None;
                                }
                            }
                        }
                    }
                }
            });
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
}

impl VolumeScanner for ParallelWalkScanner {
    fn backend_name(&self) -> &'static str {
        if self.fast_mode {
            "parallel-walk-fast"
        } else {
            "parallel-walk"
        }
    }

    fn scan_roots(&self, roots: &[PathBuf]) -> Result<FileIndex, IndexError> {
        let start = Instant::now();
        let mut canonical_roots = Vec::with_capacity(roots.len());
        let mut entries = Vec::with_capacity(16_384);
        let prune_set: Arc<HashSet<String>> = Arc::new(
            self.prune_dir_names
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect(),
        );

        for root in roots {
            if !root.exists() {
                tracing::warn!("跳过不存在的索引目录: {}", root.display());
                continue;
            }
            let normalized = normalize_root(root);
            canonical_roots.push(normalized.clone());
            self.collect_root_entries(&normalized, &prune_set, &mut entries);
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

/// 去除 Windows `std::fs::canonicalize` 产出的 `\\?\` 扩展路径前缀，避免路径展示与哈希表匹配异常
pub fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(raw) = path.to_str() {
            if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{unc}"));
            }
            if let Some(stripped) = raw.strip_prefix(r"\\?\") {
                return PathBuf::from(stripped);
            }
        }
    }
    path
}

fn normalize_root(path: &Path) -> PathBuf {
    let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    strip_windows_verbatim_prefix(canonical)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use filex_protocol::{SearchQuery, SortBy};

    use super::*;

    #[test]
    fn fast_search_prunes_heavy_dirs_while_keeping_project_and_dir_nodes() {
        let base = std::env::temp_dir().join(format!(
            "filex_prune_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("admin_front/src")).unwrap();
        fs::create_dir_all(base.join("admin_front/node_modules/vue")).unwrap();
        fs::create_dir_all(base.join("admin_front/.git/objects/ab")).unwrap();
        fs::create_dir_all(base.join(".pnpm-store/v3/files")).unwrap();

        fs::write(base.join("admin_front/package.json"), r#"{"name":"admin_front"}"#).unwrap();
        fs::write(base.join("admin_front/src/main.ts"), "console.log('hi');").unwrap();
        fs::write(base.join("admin_front/node_modules/vue/index.js"), vec![b'x'; 4096]).unwrap();
        fs::write(base.join("admin_front/.git/objects/ab/123456"), vec![b'g'; 2048]).unwrap();
        fs::write(base.join(".pnpm-store/v3/files/hashblob"), vec![b'p'; 8192]).unwrap();

        // Phase 1 快速检索：命中 admin_front、main.ts 以及 node_modules 目录本身，但不展开其内部碎文件
        let fast = ParallelWalkScanner::fast_search()
            .scan_roots(&[base.clone()])
            .unwrap();
        assert_eq!(fast.stats().scanner_backend, "parallel-walk-fast");

        let hit_admin = fast.search(&SearchQuery {
            raw: "admin_front".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert!(hit_admin.hits.iter().any(|h| h.name == "admin_front"));

        let hit_nm = fast.search(&SearchQuery {
            raw: "node_modules".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert!(hit_nm.hits.iter().any(|h| h.name == "node_modules"));

        let hit_deep_nm = fast.search(&SearchQuery {
            raw: "index.js".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert!(hit_deep_nm.hits.is_empty());

        let hit_git_obj = fast.search(&SearchQuery {
            raw: "123456".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert!(hit_git_obj.hits.is_empty());

        // Phase 2 深度扫描：精确计入 node_modules 体积，同时依然跳过 .git 与 .pnpm-store 内部对象
        let deep = ParallelWalkScanner::default()
            .scan_roots(&[base.clone()])
            .unwrap();
        assert_eq!(deep.stats().scanner_backend, "parallel-walk");

        let deep_nm = deep.search(&SearchQuery {
            raw: "node_modules".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        let nm_node = deep_nm
            .hits
            .iter()
            .find(|h| h.name == "node_modules")
            .expect("node_modules 应保留");
        assert!(nm_node.size >= 4096);

        let deep_pnpm = deep.search(&SearchQuery {
            raw: "hashblob".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert!(deep_pnpm.hits.is_empty());

        let _ = fs::remove_dir_all(&base);
    }
}
