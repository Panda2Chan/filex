#[cfg(target_os = "macos")]
pub mod fsevents_mac;
#[cfg(windows)]
pub mod usn_win;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use filex_protocol::{EntryKind, WatcherStatus};

use crate::tree::{now_unix_ms, FsChangeEvent, RawEntry};

/// 跨平台统一实时增量监听器
///
/// - Windows NTFS 盘符优先挂载 `FSCTL_READ_USN_JOURNAL` 零轮询内核日志
/// - macOS 优先挂载原生 CoreServices `FSEvents` 零轮询内核事件流
/// - 非 NTFS 盘符与 Linux 自动走轻量增量目录核对器
pub struct IncrementalWatcher {
    backend: String,
    roots: Vec<PathBuf>,
    events_applied: u64,
    last_event_unix_ms: Option<i64>,
    #[cfg(windows)]
    usn_watchers: Vec<usn_win::UsnJournalWatcher>,
    #[cfg(target_os = "macos")]
    mac_fsevents: Option<fsevents_mac::MacFsEventsWatcher>,
    fallback_snapshot: HashMap<PathBuf, (u64, Option<i64>, EntryKind)>,
}

impl IncrementalWatcher {
    pub fn new(roots: Vec<PathBuf>) -> Self {
        let roots: Vec<PathBuf> = roots
            .into_iter()
            .map(|r| {
                let canonical = std::fs::canonicalize(&r).unwrap_or(r);
                crate::scanner::strip_windows_verbatim_prefix(canonical)
            })
            .collect();

        #[cfg(windows)]
        let mut usn_watchers = Vec::new();
        #[cfg(windows)]
        {
            for root in &roots {
                if crate::scanner::ntfs_win::is_ntfs_volume_root(root) {
                    if let Some(drive) = crate::scanner::ntfs_win::extract_drive_letter(root) {
                        match usn_win::UsnJournalWatcher::open(drive) {
                            Ok(w) => usn_watchers.push(w),
                            Err(err) => {
                                tracing::warn!(
                                    "无法挂载卷 {}:\\ 的 USN Journal 监听（{}），降级到增量核对",
                                    drive,
                                    err
                                );
                            }
                        }
                    }
                }
            }
        }

        #[cfg(target_os = "macos")]
        let mac_fsevents = match fsevents_mac::MacFsEventsWatcher::open(&roots) {
            Ok(w) => Some(w),
            Err(err) => {
                tracing::warn!("无法挂载 macOS FSEvents 监听（{err}），降级到轻量增量核对");
                None
            }
        };

        #[cfg(windows)]
        let backend = if !usn_watchers.is_empty() {
            "usn-journal".to_string()
        } else {
            "poll-delta".to_string()
        };

        #[cfg(target_os = "macos")]
        let backend = if mac_fsevents.is_some() {
            "fsevents".to_string()
        } else {
            "poll-delta".to_string()
        };

        #[cfg(not(any(windows, target_os = "macos")))]
        let backend = "poll-delta".to_string();

        let fallback_snapshot = if backend == "poll-delta" {
            capture_shallow_snapshot(&roots)
        } else {
            HashMap::new()
        };

        Self {
            backend,
            roots,
            events_applied: 0,
            last_event_unix_ms: None,
            #[cfg(windows)]
            usn_watchers,
            #[cfg(target_os = "macos")]
            mac_fsevents,
            fallback_snapshot,
        }
    }

    /// 拉取自上次轮询以来的全部增量变更事件
    pub fn poll_changes(&mut self) -> Vec<FsChangeEvent> {
        let mut events = Vec::new();

        #[cfg(windows)]
        if !self.usn_watchers.is_empty() {
            for watcher in &mut self.usn_watchers {
                match watcher.poll_once() {
                    Ok(batch) => events.extend(batch),
                    Err(err) => {
                        tracing::warn!("USN Journal 轮询出错: {err}");
                    }
                }
            }
            self.record_events(&events);
            return events;
        }

        #[cfg(target_os = "macos")]
        if let Some(watcher) = self.mac_fsevents.as_mut() {
            let batch = watcher.poll_once();
            self.record_events(&batch);
            return batch;
        }

        // 通用轻量增量核对（用于非 NTFS 卷和 macOS 开发机实时联动）
        let current = capture_shallow_snapshot(&self.roots);

        for (path, &(size, modified, kind)) in &current {
            match self.fallback_snapshot.get(path) {
                None => {
                    let name = path
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_string();
                    events.push(FsChangeEvent::Upsert(RawEntry {
                        path: path.clone(),
                        parent_path: path.parent().map(Path::to_path_buf),
                        name,
                        kind,
                        own_size: if kind == EntryKind::File { size } else { 0 },
                        modified_unix_ms: modified,
                    }));
                }
                Some(&(old_size, _, old_kind)) => {
                    if kind == EntryKind::File && old_kind == EntryKind::File && size != old_size {
                        events.push(FsChangeEvent::UpdateSize {
                            path: path.clone(),
                            new_size: size,
                        });
                    }
                }
            }
        }

        for old_path in self.fallback_snapshot.keys() {
            if !current.contains_key(old_path) {
                events.push(FsChangeEvent::Remove {
                    path: old_path.clone(),
                });
            }
        }

        self.fallback_snapshot = current;
        self.record_events(&events);
        events
    }

    pub fn status(&self) -> WatcherStatus {
        WatcherStatus {
            active: !self.roots.is_empty(),
            backend: self.backend.clone(),
            watched_roots: self
                .roots
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            events_applied: self.events_applied,
            last_event_unix_ms: self.last_event_unix_ms,
        }
    }

    fn record_events(&mut self, events: &[FsChangeEvent]) {
        if !events.is_empty() {
            self.events_applied = self.events_applied.saturating_add(events.len() as u64);
            self.last_event_unix_ms = Some(now_unix_ms());
        }
    }
}

/// 采集监听目录下前两层的轻量元数据快照，避免非 NTFS 降级模式过度消耗 IO
fn capture_shallow_snapshot(roots: &[PathBuf]) -> HashMap<PathBuf, (u64, Option<i64>, EntryKind)> {
    let mut map = HashMap::new();
    for root in roots {
        if !root.exists() {
            continue;
        }
        for entry in jwalk::WalkDir::new(root)
            .max_depth(3)
            .follow_links(false)
            .skip_hidden(false)
            .into_iter()
            .flatten()
        {
            let path = entry.path();
            if path == *root {
                continue;
            }
            let ft = entry.file_type();
            let kind = if ft.is_symlink() {
                EntryKind::Symlink
            } else if ft.is_dir() {
                EntryKind::Directory
            } else {
                EntryKind::File
            };
            let (size, modified) = match entry.metadata() {
                Ok(m) => {
                    let s = if kind == EntryKind::File { m.len() } else { 0 };
                    let t = m
                        .modified()
                        .ok()
                        .and_then(|st| st.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_millis() as i64);
                    (s, t)
                }
                Err(_) => (0, None),
            };
            map.insert(path, (size, modified, kind));
        }
    }
    map
}
