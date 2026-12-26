#![cfg(target_os = "macos")]

use std::collections::{BTreeSet, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::UNIX_EPOCH;

use filex_protocol::EntryKind;
use notify::event::{ModifyKind, RenameMode};
use notify::{Config, Event, EventKind, FsEventWatcher, RecursiveMode, Watcher};

use crate::scanner::{ParallelWalkScanner, ALWAYS_PRUNE_DIR_NAMES};
use crate::tree::{FsChangeEvent, RawEntry};

/// macOS 原生 CoreServices FSEvents 实时增量监听器
///
/// 通过内核级路径事件流递归监听全部索引根目录，不消耗海量文件描述符，
/// 无需提权即可在毫秒级捕获新建、修改、重命名与删除变更。
pub struct MacFsEventsWatcher {
    _watcher: FsEventWatcher,
    rx: Receiver<notify::Result<Event>>,
    watched_roots: HashSet<PathBuf>,
    pruned_names: HashSet<&'static str>,
}

impl MacFsEventsWatcher {
    pub fn open(roots: &[PathBuf]) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let mut watcher = FsEventWatcher::new(
            move |res| {
                let _ = tx.send(res);
            },
            Config::default(),
        )
        .map_err(|e| format!("初始化 macOS FSEvents 流失败: {e}"))?;

        let mut watched_roots = HashSet::new();
        for root in roots {
            if !root.exists() {
                continue;
            }
            let canonical = std::fs::canonicalize(root).unwrap_or_else(|_| root.clone());
            if watched_roots.contains(&canonical) {
                continue;
            }
            watcher
                .watch(&canonical, RecursiveMode::Recursive)
                .map_err(|e| format!("注册 FSEvents 监听目录 {} 失败: {e}", canonical.display()))?;
            watched_roots.insert(canonical);
        }

        if watched_roots.is_empty() {
            return Err("没有可监听的有效根目录".into());
        }

        let pruned_names = ALWAYS_PRUNE_DIR_NAMES.iter().copied().collect();

        Ok(Self {
            _watcher: watcher,
            rx,
            watched_roots,
            pruned_names,
        })
    }

    /// 排空本周期内内核投递的全部 FSEvents，去重并核对磁盘真实状态后转为增量事件
    pub fn poll_once(&mut self) -> Vec<FsChangeEvent> {
        let mut rename_events = Vec::new();
        let mut touched_paths = BTreeSet::new();
        let mut new_dir_candidates = BTreeSet::new();

        while let Ok(item) = self.rx.try_recv() {
            let Ok(event) = item else {
                continue;
            };

            // 忽略纯读取/访问事件，零无用写入开销
            if matches!(event.kind, EventKind::Access(_)) {
                continue;
            }

            if matches!(
                event.kind,
                EventKind::Modify(ModifyKind::Name(RenameMode::Both))
            ) && event.paths.len() == 2
            {
                let old_path = &event.paths[0];
                let new_path = &event.paths[1];
                if !self.has_pruned_ancestor(old_path) && !self.has_pruned_ancestor(new_path) {
                    rename_events.push(FsChangeEvent::Rename {
                        old_path: old_path.clone(),
                        new_path: new_path.clone(),
                    });
                }
                continue;
            }

            let may_introduce_dir = matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
            );

            for path in event.paths {
                if self.has_pruned_ancestor(&path) {
                    continue;
                }
                if may_introduce_dir && !self.watched_roots.contains(&path) {
                    new_dir_candidates.insert(path.clone());
                }
                touched_paths.insert(path);
            }
        }

        if rename_events.is_empty() && touched_paths.is_empty() {
            return Vec::new();
        }

        let mut out = rename_events;
        let mut expanded_dirs = Vec::new();

        for path in touched_paths {
            match std::fs::symlink_metadata(&path) {
                Ok(meta) => {
                    let ft = meta.file_type();
                    let kind = if ft.is_symlink() {
                        EntryKind::Symlink
                    } else if ft.is_dir() {
                        EntryKind::Directory
                    } else {
                        EntryKind::File
                    };
                    let own_size = if kind == EntryKind::File {
                        meta.len()
                    } else {
                        0
                    };
                    let modified_unix_ms = meta
                        .modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as i64);

                    let name = if self.watched_roots.contains(&path) {
                        path.to_string_lossy().into_owned()
                    } else {
                        match path.file_name().and_then(|s| s.to_str()) {
                            Some(n) if !n.is_empty() => n.to_string(),
                            _ => continue,
                        }
                    };
                    let parent_path = if self.watched_roots.contains(&path) {
                        None
                    } else {
                        path.parent().map(Path::to_path_buf)
                    };

                    if kind == EntryKind::Directory
                        && new_dir_candidates.contains(&path)
                        && !self.is_pruned_dir_name(&name)
                    {
                        expanded_dirs.push(path.clone());
                    }

                    out.push(FsChangeEvent::Upsert(RawEntry {
                        path,
                        parent_path,
                        name,
                        kind,
                        own_size,
                        modified_unix_ms,
                    }));
                }
                Err(err) if err.kind() == ErrorKind::NotFound => {
                    out.push(FsChangeEvent::Remove { path });
                }
                Err(_) => {}
            }
        }

        // 若整个目录通过 Finder/mv 一次性移入或重命名（macOS FSEvents 常拆成独立 RenameMode::Any），
        // 对新出现的非根子目录做一次轻量快扫以同步其内部文件，避免空壳目录漏索
        if !expanded_dirs.is_empty() {
            let scanner = ParallelWalkScanner::fast_search();
            for dir in expanded_dirs {
                if let Ok((_, entries)) = scanner.scan_single_root_entries(&dir) {
                    for entry in entries {
                        if entry.path == dir || self.has_pruned_ancestor(&entry.path) {
                            continue;
                        }
                        out.push(FsChangeEvent::Upsert(entry));
                    }
                }
            }
        }

        out
    }

    fn is_pruned_dir_name(&self, name: &str) -> bool {
        self.pruned_names.contains(name.to_ascii_lowercase().as_str())
    }

    fn has_pruned_ancestor(&self, path: &Path) -> bool {
        for anc in path.ancestors().skip(1) {
            if let Some(name) = anc.file_name().and_then(|s| s.to_str()) {
                if self.is_pruned_dir_name(name) {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::thread;
    use std::time::{Duration, Instant};

    use filex_protocol::{SearchQuery, SortBy};

    use crate::scanner::{SmartScanner, VolumeScanner};
    use crate::watcher::IncrementalWatcher;

    #[test]
    fn fsevents_watcher_syncs_create_resize_rename_and_delete_live() {
        let raw_tmp = std::env::temp_dir().join(format!(
            "filex-fsevents-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&raw_tmp).unwrap();
        let tmp = fs::canonicalize(&raw_tmp).unwrap();

        let mut index = SmartScanner.scan_roots(&[tmp.clone()]).unwrap();
        let mut watcher = IncrementalWatcher::new(vec![tmp.clone()]);
        assert_eq!(watcher.status().backend, "fsevents");
        assert!(watcher.status().active);

        let drain_until = |watcher: &mut IncrementalWatcher,
                           index: &mut crate::FileIndex,
                           pred: &dyn Fn(&crate::FileIndex) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                let events = watcher.poll_changes();
                for ev in events {
                    index.apply_change(ev);
                }
                if pred(index) {
                    return true;
                }
                thread::sleep(Duration::from_millis(80));
            }
            false
        };

        // 1. 新建文件应被 FSEvents 实时捕获并立即可搜
        let f1 = tmp.join("广告素材_实时测试.txt");
        fs::write(&f1, vec![b'a'; 1024]).unwrap();
        assert!(
            drain_until(&mut watcher, &mut index, &|idx| {
                idx.get_by_path(&f1).map(|n| n.effective_size()) == Some(1024)
            }),
            "FSEvents 未能在超时前捕获新建文件"
        );

        let hit = index.search(&SearchQuery {
            raw: "实时测试".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert_eq!(hit.hits.len(), 1);
        assert_eq!(hit.hits[0].size, 1024);

        // 2. 扩写文件应实时更新目录聚合体积
        fs::write(&f1, vec![b'b'; 4096]).unwrap();
        assert!(
            drain_until(&mut watcher, &mut index, &|idx| {
                idx.get_by_path(&f1).map(|n| n.effective_size()) == Some(4096)
                    && idx.get_by_path(&tmp).map(|n| n.effective_size()) == Some(4096)
            }),
            "FSEvents 未能同步文件体积变更"
        );

        // 3. 重命名文件应同步移除旧名并可搜新名
        let f2 = tmp.join("重命名后素材.txt");
        fs::rename(&f1, &f2).unwrap();
        assert!(
            drain_until(&mut watcher, &mut index, &|idx| {
                idx.get_by_path(&f1).is_none()
                    && idx.get_by_path(&f2).map(|n| n.effective_size()) == Some(4096)
            }),
            "FSEvents 未能同步文件重命名"
        );

        // 4. 删除文件应立即归零目录体积
        fs::remove_file(&f2).unwrap();
        assert!(
            drain_until(&mut watcher, &mut index, &|idx| {
                idx.get_by_path(&f2).is_none()
                    && idx.get_by_path(&tmp).map(|n| n.effective_size()) == Some(0)
            }),
            "FSEvents 未能同步文件删除"
        );

        assert!(watcher.status().events_applied >= 4);
        let _ = fs::remove_dir_all(&tmp);
    }
}
