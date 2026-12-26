use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use filex_protocol::{EntryKind, IndexStats};

/// 扫描器产出的原始条目，用于批量灌入内存索引树
#[derive(Debug, Clone)]
pub struct RawEntry {
    pub path: PathBuf,
    pub parent_path: Option<PathBuf>,
    pub name: String,
    pub kind: EntryKind,
    pub own_size: u64,
    pub modified_unix_ms: Option<i64>,
}

/// 实时文件系统增量变更事件（由 Windows USN Journal 或通用监听器产出）
#[derive(Debug, Clone)]
pub enum FsChangeEvent {
    Upsert(RawEntry),
    UpdateSize { path: PathBuf, new_size: u64 },
    Rename { old_path: PathBuf, new_path: PathBuf },
    Remove { path: PathBuf },
}

/// 紧凑内存目录树节点
///
/// 通过父指针回溯拼装完整路径，避免在百万级节点中重复存储长路径字符串，大幅降低内存占用。
#[derive(Debug, Clone)]
pub struct FileNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub name_lower: String,
    pub extension_lower: Option<String>,
    pub kind: EntryKind,
    /// 文件自身字节数；目录为 0
    pub own_size: u64,
    /// 聚合后的总字节数（文件 = own_size；目录 = 全部后代文件大小之和）
    pub subtree_size: u64,
    pub descendant_files: u64,
    pub descendant_dirs: u64,
    pub children: Vec<u32>,
    pub modified_unix_ms: Option<i64>,
    pub deleted: bool,
}

impl FileNode {
    #[inline]
    pub fn is_dir(&self) -> bool {
        self.kind == EntryKind::Directory
    }

    #[inline]
    pub fn effective_size(&self) -> u64 {
        if self.is_dir() {
            self.subtree_size
        } else {
            self.own_size
        }
    }
}

/// FileX 内存索引核心结构
#[derive(Debug, Clone)]
pub struct FileIndex {
    pub(crate) nodes: Vec<FileNode>,
    pub(crate) path_to_id: HashMap<PathBuf, u32>,
    pub(crate) root_ids: Vec<u32>,
    pub(crate) roots: Vec<PathBuf>,
    pub(crate) scanner_backend: String,
    pub(crate) scan_duration_ms: u64,
    pub(crate) last_updated_unix_ms: i64,
}

impl Default for FileIndex {
    fn default() -> Self {
        Self::new("uninitialized")
    }
}

impl FileIndex {
    pub fn new(scanner_backend: impl Into<String>) -> Self {
        Self {
            nodes: Vec::new(),
            path_to_id: HashMap::new(),
            root_ids: Vec::new(),
            roots: Vec::new(),
            scanner_backend: scanner_backend.into(),
            scan_duration_ms: 0,
            last_updated_unix_ms: now_unix_ms(),
        }
    }

    /// 批量构建内存目录树并自底向上聚合所有目录体积
    pub fn build_from_entries(
        roots: Vec<PathBuf>,
        entries: Vec<RawEntry>,
        scanner_backend: impl Into<String>,
        scan_duration_ms: u64,
    ) -> Self {
        let mut index = Self::new(scanner_backend);
        index.roots = roots.clone();
        index.scan_duration_ms = scan_duration_ms;
        index.nodes.reserve(entries.len() + roots.len());
        index.path_to_id.reserve(entries.len() + roots.len());

        // 第一遍：注册所有节点
        for entry in &entries {
            if index.path_to_id.contains_key(&entry.path) {
                continue;
            }
            let id = index.nodes.len() as u32;
            let name_lower = entry.name.to_lowercase();
            let extension_lower = extract_extension_lower(&entry.name, entry.kind);
            index.nodes.push(FileNode {
                id,
                parent: None,
                name: entry.name.clone(),
                name_lower,
                extension_lower,
                kind: entry.kind,
                own_size: if entry.kind == EntryKind::Directory {
                    0
                } else {
                    entry.own_size
                },
                subtree_size: 0,
                descendant_files: 0,
                descendant_dirs: 0,
                children: Vec::new(),
                modified_unix_ms: entry.modified_unix_ms,
                deleted: false,
            });
            index.path_to_id.insert(entry.path.clone(), id);
        }

        // 第二遍：建立父子边
        for entry in &entries {
            let Some(&child_id) = index.path_to_id.get(&entry.path) else {
                continue;
            };
            let parent_id = entry
                .parent_path
                .as_ref()
                .and_then(|p| index.path_to_id.get(p).copied())
                .filter(|&pid| pid != child_id);

            index.nodes[child_id as usize].parent = parent_id;
            if let Some(pid) = parent_id {
                index.nodes[pid as usize].children.push(child_id);
            } else {
                index.root_ids.push(child_id);
            }
        }

        index.root_ids.sort_unstable();
        index.root_ids.dedup();

        // 第三遍：后序自底向上聚合目录大小与文件/目录计数
        index.rebuild_aggregates();
        index.last_updated_unix_ms = now_unix_ms();
        index
    }

    /// 后序遍历全树，一次完成全部文件夹体积汇总并按体积降序排列子节点
    pub fn rebuild_aggregates(&mut self) {
        for node in &mut self.nodes {
            if node.deleted {
                node.subtree_size = 0;
                node.descendant_files = 0;
                node.descendant_dirs = 0;
            } else if node.is_dir() {
                node.subtree_size = 0;
                node.descendant_files = 0;
                node.descendant_dirs = 0;
            } else {
                node.subtree_size = node.own_size;
                node.descendant_files = 0;
                node.descendant_dirs = 0;
            }
        }

        // 使用显式栈做迭代后序遍历，避免深层目录导致调用栈溢出
        let mut stack: Vec<(u32, bool)> = self.root_ids.iter().map(|&id| (id, false)).collect();
        while let Some((node_id, visited)) = stack.pop() {
            if self.nodes[node_id as usize].deleted {
                continue;
            }
            if !visited {
                stack.push((node_id, true));
                let children = self.nodes[node_id as usize].children.clone();
                for child_id in children {
                    if !self.nodes[child_id as usize].deleted {
                        stack.push((child_id, false));
                    }
                }
            } else if self.nodes[node_id as usize].is_dir() {
                let mut total_size = 0u64;
                let mut total_files = 0u64;
                let mut total_dirs = 0u64;

                let mut children = std::mem::take(&mut self.nodes[node_id as usize].children);
                children.retain(|&cid| !self.nodes[cid as usize].deleted);

                for &cid in &children {
                    let child = &self.nodes[cid as usize];
                    total_size = total_size.saturating_add(child.effective_size());
                    if child.is_dir() {
                        total_dirs = total_dirs
                            .saturating_add(1)
                            .saturating_add(child.descendant_dirs);
                        total_files = total_files.saturating_add(child.descendant_files);
                    } else {
                        total_files = total_files.saturating_add(1);
                    }
                }

                // 预先按体积降序排列子节点，保证磁盘占用视图 O(1) 展示 Top 项
                children.sort_unstable_by(|&a, &b| {
                    self.nodes[b as usize]
                        .effective_size()
                        .cmp(&self.nodes[a as usize].effective_size())
                        .then_with(|| self.nodes[a as usize].name_lower.cmp(&self.nodes[b as usize].name_lower))
                });

                let node = &mut self.nodes[node_id as usize];
                node.children = children;
                node.subtree_size = total_size;
                node.descendant_files = total_files;
                node.descendant_dirs = total_dirs;
            }
        }
    }

    /// 增量更新单个文件体积，沿父节点链 O(depth) 同步更新所有祖先目录总大小
    ///
    /// 该方法直接供 M2 的 USN Journal 实时变更监听器调用。
    pub fn update_file_size(&mut self, path: &Path, new_size: u64) -> bool {
        let Some(&node_id) = self.path_to_id.get(path) else {
            return false;
        };
        let node = &mut self.nodes[node_id as usize];
        if node.deleted || node.is_dir() {
            return false;
        }
        let old_size = node.own_size;
        if old_size == new_size {
            return true;
        }
        node.own_size = new_size;
        node.subtree_size = new_size;

        let delta = new_size as i128 - old_size as i128;
        let mut cursor = node.parent;
        while let Some(pid) = cursor {
            let parent = &mut self.nodes[pid as usize];
            parent.subtree_size = apply_signed_delta(parent.subtree_size, delta);
            cursor = parent.parent;
        }
        self.last_updated_unix_ms = now_unix_ms();
        true
    }

    /// 增量新增文件/目录节点，并向上同步祖先目录体积与计数
    pub fn insert_entry(&mut self, entry: RawEntry) -> u32 {
        if let Some(&existing_id) = self.path_to_id.get(&entry.path) {
            if !self.nodes[existing_id as usize].deleted {
                if entry.modified_unix_ms.is_some() {
                    self.nodes[existing_id as usize].modified_unix_ms = entry.modified_unix_ms;
                }
                if !self.nodes[existing_id as usize].is_dir() {
                    self.update_file_size(&entry.path, entry.own_size);
                }
                return existing_id;
            }
        }

        let parent_id = entry
            .parent_path
            .as_ref()
            .and_then(|p| self.path_to_id.get(p).copied());
        let id = self.nodes.len() as u32;
        let is_dir = entry.kind == EntryKind::Directory;
        let own_size = if is_dir { 0 } else { entry.own_size };
        let name_lower = entry.name.to_lowercase();
        let extension_lower = extract_extension_lower(&entry.name, entry.kind);

        self.nodes.push(FileNode {
            id,
            parent: parent_id,
            name: entry.name,
            name_lower,
            extension_lower,
            kind: entry.kind,
            own_size,
            subtree_size: own_size,
            descendant_files: 0,
            descendant_dirs: 0,
            children: Vec::new(),
            modified_unix_ms: entry.modified_unix_ms,
            deleted: false,
        });
        self.path_to_id.insert(entry.path, id);

        if let Some(pid) = parent_id {
            self.nodes[pid as usize].children.push(id);
            let mut cursor = Some(pid);
            while let Some(anc_id) = cursor {
                let anc = &mut self.nodes[anc_id as usize];
                anc.subtree_size = anc.subtree_size.saturating_add(own_size);
                if is_dir {
                    anc.descendant_dirs = anc.descendant_dirs.saturating_add(1);
                } else {
                    anc.descendant_files = anc.descendant_files.saturating_add(1);
                }
                cursor = anc.parent;
            }
        } else {
            self.root_ids.push(id);
        }

        self.last_updated_unix_ms = now_unix_ms();
        id
    }

    /// 增量删除文件或整个目录子树，并向上同步扣减祖先体积与计数
    pub fn remove_path(&mut self, path: &Path) -> bool {
        let Some(&node_id) = self.path_to_id.get(path) else {
            return false;
        };
        if self.nodes[node_id as usize].deleted {
            return false;
        }

        let removed_size = self.nodes[node_id as usize].effective_size();
        let removed_files = if self.nodes[node_id as usize].is_dir() {
            self.nodes[node_id as usize].descendant_files
        } else {
            1
        };
        let removed_dirs = if self.nodes[node_id as usize].is_dir() {
            self.nodes[node_id as usize].descendant_dirs + 1
        } else {
            0
        };
        let parent = self.nodes[node_id as usize].parent;

        // 标记整个子树为软删除，避免破坏已有节点下标
        let mut stack = vec![node_id];
        while let Some(cid) = stack.pop() {
            if self.nodes[cid as usize].deleted {
                continue;
            }
            self.nodes[cid as usize].deleted = true;
            let children = self.nodes[cid as usize].children.clone();
            stack.extend(children);
        }

        if let Some(pid) = parent {
            self.nodes[pid as usize].children.retain(|&c| c != node_id);
            let mut cursor = Some(pid);
            while let Some(anc_id) = cursor {
                let anc = &mut self.nodes[anc_id as usize];
                anc.subtree_size = anc.subtree_size.saturating_sub(removed_size);
                anc.descendant_files = anc.descendant_files.saturating_sub(removed_files);
                anc.descendant_dirs = anc.descendant_dirs.saturating_sub(removed_dirs);
                cursor = anc.parent;
            }
        } else {
            self.root_ids.retain(|&rid| rid != node_id);
        }

        self.path_to_id.remove(path);
        self.last_updated_unix_ms = now_unix_ms();
        true
    }

    /// 增量重命名或跨目录移动文件/目录，自动同步旧/新祖先链体积与计数
    pub fn rename_path(&mut self, old_path: &Path, new_path: &Path) -> bool {
        if old_path == new_path {
            return true;
        }
        let Some(&node_id) = self.path_to_id.get(old_path) else {
            return false;
        };
        if self.nodes[node_id as usize].deleted {
            return false;
        }
        let Some(new_name) = new_path.file_name().and_then(|s| s.to_str()) else {
            return false;
        };

        let old_parent = self.nodes[node_id as usize].parent;
        let new_parent = new_path
            .parent()
            .and_then(|p| self.path_to_id.get(p).copied())
            .filter(|&pid| pid != node_id);

        let moved_size = self.nodes[node_id as usize].effective_size();
        let moved_files = if self.nodes[node_id as usize].is_dir() {
            self.nodes[node_id as usize].descendant_files
        } else {
            1
        };
        let moved_dirs = if self.nodes[node_id as usize].is_dir() {
            self.nodes[node_id as usize].descendant_dirs + 1
        } else {
            0
        };

        // 收集子树旧路径以便精确刷新 path_to_id
        let mut subtree_ids = Vec::new();
        let mut stack = vec![node_id];
        while let Some(cid) = stack.pop() {
            if self.nodes[cid as usize].deleted {
                continue;
            }
            subtree_ids.push(cid);
            stack.extend(self.nodes[cid as usize].children.iter().copied());
        }
        for &cid in &subtree_ids {
            let old_p = self.resolve_path(cid);
            self.path_to_id.remove(&old_p);
        }

        // 若父目录发生变化，先从旧祖先链扣减、再向新祖先链累加
        if old_parent != new_parent {
            if let Some(opid) = old_parent {
                self.nodes[opid as usize].children.retain(|&c| c != node_id);
                let mut cursor = Some(opid);
                while let Some(anc_id) = cursor {
                    let anc = &mut self.nodes[anc_id as usize];
                    anc.subtree_size = anc.subtree_size.saturating_sub(moved_size);
                    anc.descendant_files = anc.descendant_files.saturating_sub(moved_files);
                    anc.descendant_dirs = anc.descendant_dirs.saturating_sub(moved_dirs);
                    cursor = anc.parent;
                }
            } else {
                self.root_ids.retain(|&rid| rid != node_id);
            }

            if let Some(npid) = new_parent {
                self.nodes[npid as usize].children.push(node_id);
                let mut cursor = Some(npid);
                while let Some(anc_id) = cursor {
                    let anc = &mut self.nodes[anc_id as usize];
                    anc.subtree_size = anc.subtree_size.saturating_add(moved_size);
                    anc.descendant_files = anc.descendant_files.saturating_add(moved_files);
                    anc.descendant_dirs = anc.descendant_dirs.saturating_add(moved_dirs);
                    cursor = anc.parent;
                }
            } else {
                self.root_ids.push(node_id);
            }
            self.nodes[node_id as usize].parent = new_parent;
        }

        // 更新节点自身名称与扩展名
        {
            let node = &mut self.nodes[node_id as usize];
            node.name = new_name.to_string();
            node.name_lower = new_name.to_lowercase();
            node.extension_lower = extract_extension_lower(new_name, node.kind);
        }

        // 重新登记子树新路径
        for &cid in &subtree_ids {
            let updated_path = self.resolve_path(cid);
            self.path_to_id.insert(updated_path, cid);
        }

        self.sort_children_by_size(old_parent);
        if new_parent != old_parent {
            self.sort_children_by_size(new_parent);
        }
        self.last_updated_unix_ms = now_unix_ms();
        true
    }

    /// 统一应用单条实时文件系统变更事件
    pub fn apply_change(&mut self, event: FsChangeEvent) -> bool {
        match event {
            FsChangeEvent::Upsert(entry) => {
                let parent = entry
                    .parent_path
                    .as_ref()
                    .and_then(|p| self.path_to_id.get(p).copied());
                self.insert_entry(entry);
                self.sort_children_by_size(parent);
                true
            }
            FsChangeEvent::UpdateSize { path, new_size } => {
                let parent = self.get_by_path(&path).and_then(|n| n.parent);
                let ok = self.update_file_size(&path, new_size);
                if ok {
                    self.sort_children_by_size(parent);
                }
                ok
            }
            FsChangeEvent::Rename { old_path, new_path } => {
                self.rename_path(&old_path, &new_path)
            }
            FsChangeEvent::Remove { path } => self.remove_path(&path),
        }
    }

    fn sort_children_by_size(&mut self, parent_id: Option<u32>) {
        let Some(pid) = parent_id else {
            return;
        };
        let mut children = std::mem::take(&mut self.nodes[pid as usize].children);
        children.retain(|&cid| !self.nodes[cid as usize].deleted);
        children.sort_unstable_by(|&a, &b| {
            self.nodes[b as usize]
                .effective_size()
                .cmp(&self.nodes[a as usize].effective_size())
                .then_with(|| {
                    self.nodes[a as usize]
                        .name_lower
                        .cmp(&self.nodes[b as usize].name_lower)
                })
        });
        self.nodes[pid as usize].children = children;
    }

    /// 按需向上回溯拼装完整路径
    pub fn resolve_path(&self, node_id: u32) -> PathBuf {
        let mut segments: Vec<&str> = Vec::new();
        let mut cursor = Some(node_id);
        while let Some(id) = cursor {
            let node = &self.nodes[id as usize];
            segments.push(&node.name);
            cursor = node.parent;
        }
        segments.reverse();
        let mut path = PathBuf::new();
        for seg in segments {
            path.push(seg);
        }
        path
    }

    /// 获取节点的父目录完整路径字符串
    pub fn resolve_parent_path(&self, node_id: u32) -> String {
        match self.nodes[node_id as usize].parent {
            Some(pid) => self.resolve_path(pid).to_string_lossy().into_owned(),
            None => String::new(),
        }
    }

    pub fn get_by_path(&self, path: &Path) -> Option<&FileNode> {
        self.path_to_id
            .get(path)
            .copied()
            .and_then(|id| self.nodes.get(id as usize))
            .filter(|n| !n.deleted)
    }

    pub fn get(&self, id: u32) -> Option<&FileNode> {
        self.nodes.get(id as usize).filter(|n| !n.deleted)
    }

    pub fn nodes(&self) -> &[FileNode] {
        &self.nodes
    }

    pub fn root_ids(&self) -> &[u32] {
        &self.root_ids
    }

    pub fn stats(&self) -> IndexStats {
        let mut total_files = 0usize;
        let mut total_dirs = 0usize;
        for node in &self.nodes {
            if node.deleted {
                continue;
            }
            if node.is_dir() {
                total_dirs += 1;
            } else {
                total_files += 1;
            }
        }
        let total_size: u64 = self
            .root_ids
            .iter()
            .filter_map(|&id| self.get(id))
            .map(|n| n.effective_size())
            .sum();

        IndexStats {
            roots: self
                .roots
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect(),
            scanner_backend: self.scanner_backend.clone(),
            total_entries: total_files + total_dirs,
            total_files,
            total_dirs,
            total_size,
            scan_duration_ms: self.scan_duration_ms,
            last_updated_unix_ms: self.last_updated_unix_ms,
        }
    }
}

fn extract_extension_lower(name: &str, kind: EntryKind) -> Option<String> {
    if kind == EntryKind::Directory {
        return None;
    }
    Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_lowercase())
}

fn apply_signed_delta(current: u64, delta: i128) -> u64 {
    if delta >= 0 {
        current.saturating_add(delta as u64)
    } else {
        current.saturating_sub(delta.unsigned_abs() as u64)
    }
}

pub(crate) fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_index() -> FileIndex {
        let entries = vec![
            RawEntry {
                path: PathBuf::from("/root"),
                parent_path: None,
                name: "/root".into(),
                kind: EntryKind::Directory,
                own_size: 0,
                modified_unix_ms: None,
            },
            RawEntry {
                path: PathBuf::from("/root/apps"),
                parent_path: Some(PathBuf::from("/root")),
                name: "apps".into(),
                kind: EntryKind::Directory,
                own_size: 0,
                modified_unix_ms: None,
            },
            RawEntry {
                path: PathBuf::from("/root/apps/code.exe"),
                parent_path: Some(PathBuf::from("/root/apps")),
                name: "code.exe".into(),
                kind: EntryKind::File,
                own_size: 120_000,
                modified_unix_ms: Some(1_700_000_000_000),
            },
            RawEntry {
                path: PathBuf::from("/root/apps/unins000.exe"),
                parent_path: Some(PathBuf::from("/root/apps")),
                name: "unins000.exe".into(),
                kind: EntryKind::File,
                own_size: 30_000,
                modified_unix_ms: Some(1_700_000_000_000),
            },
            RawEntry {
                path: PathBuf::from("/root/video.mp4"),
                parent_path: Some(PathBuf::from("/root")),
                name: "video.mp4".into(),
                kind: EntryKind::File,
                own_size: 500_000,
                modified_unix_ms: Some(1_700_000_000_000),
            },
        ];
        FileIndex::build_from_entries(vec![PathBuf::from("/root")], entries, "test", 1)
    }

    #[test]
    fn aggregates_directory_sizes_and_counts() {
        let index = sample_index();
        let root = index.get_by_path(Path::new("/root")).unwrap();
        let apps = index.get_by_path(Path::new("/root/apps")).unwrap();

        assert_eq!(apps.subtree_size, 150_000);
        assert_eq!(apps.descendant_files, 2);
        assert_eq!(root.subtree_size, 650_000);
        assert_eq!(root.descendant_files, 3);
        assert_eq!(root.descendant_dirs, 1);

        // 子节点应按体积降序排列：video.mp4 (500k) > apps (150k)
        assert_eq!(index.get(root.children[0]).unwrap().name, "video.mp4");
        assert_eq!(index.get(root.children[1]).unwrap().name, "apps");
    }

    #[test]
    fn incremental_size_update_propagates_to_ancestors() {
        let mut index = sample_index();
        assert!(index.update_file_size(Path::new("/root/apps/code.exe"), 220_000));

        assert_eq!(
            index.get_by_path(Path::new("/root/apps")).unwrap().subtree_size,
            250_000
        );
        assert_eq!(
            index.get_by_path(Path::new("/root")).unwrap().subtree_size,
            750_000
        );

        assert!(index.remove_path(Path::new("/root/apps")));
        assert_eq!(
            index.get_by_path(Path::new("/root")).unwrap().subtree_size,
            500_000
        );
        assert_eq!(
            index
                .get_by_path(Path::new("/root"))
                .unwrap()
                .descendant_files,
            1
        );
    }

    #[test]
    fn cross_directory_rename_rebalances_ancestor_sizes() {
        let mut index = sample_index();
        index.apply_change(FsChangeEvent::Upsert(RawEntry {
            path: PathBuf::from("/root/archive"),
            parent_path: Some(PathBuf::from("/root")),
            name: "archive".into(),
            kind: EntryKind::Directory,
            own_size: 0,
            modified_unix_ms: None,
        }));

        // 把 /root/apps/code.exe (120_000) 移动到 /root/archive/vscode.exe
        assert!(index.apply_change(FsChangeEvent::Rename {
            old_path: PathBuf::from("/root/apps/code.exe"),
            new_path: PathBuf::from("/root/archive/vscode.exe"),
        }));

        assert!(index.get_by_path(Path::new("/root/apps/code.exe")).is_none());
        assert_eq!(
            index
                .get_by_path(Path::new("/root/archive/vscode.exe"))
                .unwrap()
                .own_size,
            120_000
        );
        assert_eq!(
            index.get_by_path(Path::new("/root/apps")).unwrap().subtree_size,
            30_000
        );
        assert_eq!(
            index
                .get_by_path(Path::new("/root/archive"))
                .unwrap()
                .subtree_size,
            120_000
        );
        assert_eq!(
            index.get_by_path(Path::new("/root")).unwrap().subtree_size,
            650_000
        );
    }
}
