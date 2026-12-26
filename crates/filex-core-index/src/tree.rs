use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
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

/// 实时文件系统增量变更事件（由 Windows USN Journal、macOS FSEvents 或通用监听器产出）
#[derive(Debug, Clone)]
pub enum FsChangeEvent {
    Upsert(RawEntry),
    UpdateSize { path: PathBuf, new_size: u64 },
    Rename { old_path: PathBuf, new_path: PathBuf },
    Remove { path: PathBuf },
}

/// 紧凑内存目录树节点
///
/// 通过父指针回溯拼装完整路径，并彻底取消全路径反向哈希表 `path_to_id`，
/// 避免在百万级节点中重复存储长路径字符串，大幅降低常驻内存。
#[derive(Debug, Clone)]
pub struct FileNode {
    pub id: u32,
    pub parent: Option<u32>,
    pub name: String,
    pub name_lower: String,
    pub extension_lower: Option<String>,
    pub kind: EntryKind,
    /// 文件自身字节数；对已汇总的重型剪枝目录（如 `node_modules`）则保存其内部汇总字节数
    pub own_size: u64,
    /// 聚合后的总字节数（文件 = own_size；目录 = own_size + 全部显式子节点大小之和）
    pub subtree_size: u64,
    /// 目录后代文件总数（含重型剪枝目录汇总计入的文件数）
    pub descendant_files: u32,
    /// 目录后代子目录总数（含重型剪枝目录汇总计入的子目录数）
    pub descendant_dirs: u32,
    /// 仅用于未展开子节点的重型剪枝目录（如 `node_modules`）：记录其内部汇总的文件/目录数，
    /// 让 `rebuild_aggregates` 与快照加载都能保持 100% 一致的目录占用与计数
    pub pruned_files: u32,
    pub pruned_dirs: u32,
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

    /// 是否为“只汇总体积、未展开内部碎文件”的重型目录节点
    #[inline]
    pub fn is_summarized_pruned_dir(&self) -> bool {
        self.is_dir()
            && self.children.is_empty()
            && (self.own_size > 0 || self.pruned_files > 0 || self.pruned_dirs > 0)
    }
}

/// FileX 轻量内存索引核心结构（无 `HashMap<PathBuf, u32>` 全路径内存冗余）
#[derive(Debug, Clone)]
pub struct FileIndex {
    pub(crate) nodes: Vec<FileNode>,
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
            root_ids: Vec::new(),
            roots: Vec::new(),
            scanner_backend: scanner_backend.into(),
            scan_duration_ms: 0,
            last_updated_unix_ms: now_unix_ms(),
        }
    }

    /// 批量构建内存目录树并自底向上聚合所有目录体积
    ///
    /// 构建期间仅借用 `&Path` 临时建立父子边，构建结束立即释放哈希表并收缩 `Vec` 冗余容量。
    pub fn build_from_entries(
        roots: Vec<PathBuf>,
        entries: Vec<RawEntry>,
        scanner_backend: impl Into<String>,
        scan_duration_ms: u64,
    ) -> Self {
        let mut index = Self::new(scanner_backend);
        index.roots = roots.clone();
        index.scan_duration_ms = scan_duration_ms;
        index.nodes.reserve(entries.len());

        let mut path_to_id: HashMap<&Path, u32> = HashMap::with_capacity(entries.len());

        // 第一遍：注册所有节点
        for entry in &entries {
            if path_to_id.contains_key(entry.path.as_path()) {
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
                pruned_files: 0,
                pruned_dirs: 0,
                children: Vec::new(),
                modified_unix_ms: entry.modified_unix_ms,
                deleted: false,
            });
            path_to_id.insert(entry.path.as_path(), id);
        }

        // 第二遍：建立父子边
        for entry in &entries {
            let Some(&child_id) = path_to_id.get(entry.path.as_path()) else {
                continue;
            };
            let parent_id = entry
                .parent_path
                .as_ref()
                .and_then(|p| path_to_id.get(p.as_path()).copied())
                .filter(|&pid| pid != child_id);

            index.nodes[child_id as usize].parent = parent_id;
            if let Some(pid) = parent_id {
                index.nodes[pid as usize].children.push(child_id);
            } else {
                index.root_ids.push(child_id);
            }
        }

        drop(path_to_id);

        index.root_ids.sort_unstable();
        index.root_ids.dedup();
        index.nodes.shrink_to_fit();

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
                node.subtree_size = node.own_size;
                node.descendant_files = node.pruned_files;
                node.descendant_dirs = node.pruned_dirs;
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
                let mut total_size = self.nodes[node_id as usize].own_size;
                let mut total_files = self.nodes[node_id as usize].pruned_files;
                let mut total_dirs = self.nodes[node_id as usize].pruned_dirs;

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
                        .then_with(|| {
                            self.nodes[a as usize]
                                .name_lower
                                .cmp(&self.nodes[b as usize].name_lower)
                        })
                });
                children.shrink_to_fit();

                let node = &mut self.nodes[node_id as usize];
                node.children = children;
                node.subtree_size = total_size;
                node.descendant_files = total_files;
                node.descendant_dirs = total_dirs;
            }
        }
    }

    /// 零额外内存占用地沿目录树按路径段定位节点 ID（替代原先占数百 MB 的 `path_to_id`）
    pub fn find_id_by_path(&self, path: &Path) -> Option<u32> {
        let stripped = crate::scanner::strip_windows_verbatim_prefix(path.to_path_buf());
        let target_path = stripped.as_path();

        // 收集所有能匹配前缀的根节点，按前缀深度降序尝试（最长前缀优先）
        let mut candidates: Vec<(usize, u32, Vec<&OsStr>)> = Vec::new();
        for &rid in &self.root_ids {
            let Some(root_node) = self.nodes.get(rid as usize) else {
                continue;
            };
            if root_node.deleted {
                continue;
            }
            let root_path = Path::new(&root_node.name);
            if let Some((matched_len, remaining)) = strip_root_prefix(target_path, root_path) {
                candidates.push((matched_len, rid, remaining));
            }
        }
        candidates.sort_unstable_by(|a, b| b.0.cmp(&a.0));

        for (_, rid, remaining) in candidates {
            let mut curr = rid;
            let mut ok = true;
            for seg in remaining {
                let seg_str = seg.to_string_lossy();
                let mut found = None;
                // 先精确匹配（零分配），未命中再按小写兜底（兼容 Windows 与 macOS APFS 大小写不敏感）
                for &cid in &self.nodes[curr as usize].children {
                    let child = &self.nodes[cid as usize];
                    if !child.deleted && child.name == seg_str.as_ref() {
                        found = Some(cid);
                        break;
                    }
                }
                if found.is_none() {
                    let seg_lower = seg_str.to_lowercase();
                    for &cid in &self.nodes[curr as usize].children {
                        let child = &self.nodes[cid as usize];
                        if !child.deleted && child.name_lower == seg_lower {
                            found = Some(cid);
                            break;
                        }
                    }
                }
                if let Some(next_id) = found {
                    curr = next_id;
                } else {
                    ok = false;
                    break;
                }
            }
            if ok {
                return Some(curr);
            }
        }
        None
    }

    /// 增量更新单个文件体积，沿父节点链 O(depth) 同步更新所有祖先目录总大小
    ///
    /// 该方法直接供 Windows USN Journal 与 macOS FSEvents 实时变更监听器调用。
    pub fn update_file_size(&mut self, path: &Path, new_size: u64) -> bool {
        let Some(node_id) = self.find_id_by_path(path) else {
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

    /// 为未展开内部碎文件的重型目录（如 `node_modules` / `target` / `Pods`）写入汇总体积与计数，
    /// 并沿祖先链 O(depth) 同步更新所有父目录总体积，彻底避免将数百万依赖碎文件灌入搜索树。
    pub fn update_dir_summary(
        &mut self,
        path: &Path,
        summary_bytes: u64,
        summary_files: u32,
        summary_dirs: u32,
    ) -> bool {
        let Some(node_id) = self.find_id_by_path(path) else {
            return false;
        };
        if self.nodes[node_id as usize].deleted || !self.nodes[node_id as usize].is_dir() {
            return false;
        }
        // 若该目录已展开真实子节点，则不叠加剪枝汇总，避免重复计算
        if !self.nodes[node_id as usize].children.is_empty() {
            return false;
        }

        let (delta_size, delta_files, delta_dirs, parent) = {
            let node = &mut self.nodes[node_id as usize];
            let ds = summary_bytes as i128 - node.own_size as i128;
            let df = summary_files as i64 - node.pruned_files as i64;
            let dd = summary_dirs as i64 - node.pruned_dirs as i64;
            if ds == 0 && df == 0 && dd == 0 {
                return true;
            }
            node.own_size = summary_bytes;
            node.subtree_size = summary_bytes;
            node.pruned_files = summary_files;
            node.pruned_dirs = summary_dirs;
            node.descendant_files = summary_files;
            node.descendant_dirs = summary_dirs;
            (ds, df, dd, node.parent)
        };

        let mut cursor = parent;
        while let Some(pid) = cursor {
            let next_parent = {
                let anc = &mut self.nodes[pid as usize];
                anc.subtree_size = apply_signed_delta(anc.subtree_size, delta_size);
                anc.descendant_files = apply_signed_delta_u32(anc.descendant_files, delta_files);
                anc.descendant_dirs = apply_signed_delta_u32(anc.descendant_dirs, delta_dirs);
                anc.parent
            };
            self.sort_children_by_size(Some(pid));
            cursor = next_parent;
        }

        self.last_updated_unix_ms = now_unix_ms();
        true
    }

    /// 收集当前树中所有尚未展开子节点的重型剪枝目录路径（供后台轻量统计汇总体积）
    pub fn collect_summarizable_heavy_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        for node in &self.nodes {
            if node.deleted || !node.is_dir() || !node.children.is_empty() {
                continue;
            }
            if crate::scanner::is_heavy_pruned_dir_name(&node.name_lower) {
                dirs.push(self.resolve_path(node.id));
            }
        }
        dirs
    }

    pub fn set_scanner_backend(&mut self, backend: impl Into<String>) {
        self.scanner_backend = backend.into();
    }

    /// 增量新增文件/目录节点，并向上同步祖先目录体积与计数
    pub fn insert_entry(&mut self, entry: RawEntry) -> u32 {
        if let Some(existing_id) = self.find_id_by_path(&entry.path) {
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
            .and_then(|p| self.find_id_by_path(p));
        let id = self.nodes.len() as u32;
        let is_dir = entry.kind == EntryKind::Directory;
        let own_size = if is_dir { 0 } else { entry.own_size };
        // 若作为孤儿/顶层节点挂入 root_ids，保留完整路径作为节点名确保 resolve_path 与反查一致
        let stored_name = if parent_id.is_none() && entry.parent_path.is_some() {
            entry.path.to_string_lossy().into_owned()
        } else {
            entry.name
        };
        let name_lower = stored_name.to_lowercase();
        let extension_lower = extract_extension_lower(&stored_name, entry.kind);

        self.nodes.push(FileNode {
            id,
            parent: parent_id,
            name: stored_name,
            name_lower,
            extension_lower,
            kind: entry.kind,
            own_size,
            subtree_size: own_size,
            descendant_files: 0,
            descendant_dirs: 0,
            pruned_files: 0,
            pruned_dirs: 0,
            children: Vec::new(),
            modified_unix_ms: entry.modified_unix_ms,
            deleted: false,
        });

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
        let Some(node_id) = self.find_id_by_path(path) else {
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
            self.nodes[node_id as usize].descendant_dirs.saturating_add(1)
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

        self.last_updated_unix_ms = now_unix_ms();
        true
    }

    /// 增量重命名或跨目录移动文件/目录，自动同步旧/新祖先链体积与计数（O(depth) 无需遍历子树）
    pub fn rename_path(&mut self, old_path: &Path, new_path: &Path) -> bool {
        if old_path == new_path {
            return true;
        }
        let Some(node_id) = self.find_id_by_path(old_path) else {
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
            .and_then(|p| self.find_id_by_path(p))
            .filter(|&pid| pid != node_id);

        let moved_size = self.nodes[node_id as usize].effective_size();
        let moved_files = if self.nodes[node_id as usize].is_dir() {
            self.nodes[node_id as usize].descendant_files
        } else {
            1
        };
        let moved_dirs = if self.nodes[node_id as usize].is_dir() {
            self.nodes[node_id as usize].descendant_dirs.saturating_add(1)
        } else {
            0
        };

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

        // 更新节点自身名称与扩展名（所有后代通过父指针自动映射至新路径）
        {
            let node = &mut self.nodes[node_id as usize];
            let effective_name = if new_parent.is_none() {
                new_path.to_string_lossy().into_owned()
            } else {
                new_name.to_string()
            };
            node.name_lower = effective_name.to_lowercase();
            node.extension_lower = extract_extension_lower(&effective_name, node.kind);
            node.name = effective_name;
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
                    .and_then(|p| self.find_id_by_path(p));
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
        self.find_id_by_path(path)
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

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    pub fn scanner_backend(&self) -> &str {
        &self.scanner_backend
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

/// 判断 `path` 是否以 `root` 为前缀，并返回匹配的组件深度与剩余的普通路径段
fn strip_root_prefix<'a>(path: &'a Path, root: &Path) -> Option<(usize, Vec<&'a OsStr>)> {
    let mut path_comps = path.components();
    let mut matched = 0usize;

    for r_comp in root.components() {
        let p_comp = path_comps.next()?;
        if !components_equal(&p_comp, &r_comp) {
            return None;
        }
        matched += 1;
    }

    let mut remaining = Vec::new();
    for p_comp in path_comps {
        match p_comp {
            Component::Normal(seg) => remaining.push(seg),
            Component::CurDir => {}
            _ => return None,
        }
    }

    Some((matched, remaining))
}

#[inline]
fn components_equal(a: &Component<'_>, b: &Component<'_>) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Component::Normal(sa), Component::Normal(sb)) => {
            sa.to_string_lossy()
                .eq_ignore_ascii_case(&sb.to_string_lossy())
        }
        (Component::Prefix(pa), Component::Prefix(pb)) => pa
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&pb.as_os_str().to_string_lossy()),
        _ => false,
    }
}

pub(crate) fn extract_extension_lower(name: &str, kind: EntryKind) -> Option<String> {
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

fn apply_signed_delta_u32(current: u32, delta: i64) -> u32 {
    if delta >= 0 {
        current.saturating_add(delta.min(u32::MAX as i64) as u32)
    } else {
        current.saturating_sub(delta.unsigned_abs().min(u32::MAX as u64) as u32)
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
        assert!(index.get_by_path(Path::new("/root/apps/code.exe")).is_none());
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

    #[test]
    fn heavy_dir_summary_updates_ancestors_and_survives_rebuild() {
        let mut index = sample_index();
        let nm_path = PathBuf::from("/root").join("node_modules");
        index.apply_change(FsChangeEvent::Upsert(RawEntry {
            path: nm_path.clone(),
            parent_path: Some(PathBuf::from("/root")),
            name: "node_modules".into(),
            kind: EntryKind::Directory,
            own_size: 0,
            modified_unix_ms: None,
        }));

        let heavy_dirs = index.collect_summarizable_heavy_dirs();
        assert_eq!(heavy_dirs, vec![nm_path.clone()]);

        assert!(index.update_dir_summary(&nm_path, 900_000, 12_000, 1_500));
        let nm = index.get_by_path(&nm_path).unwrap();
        assert!(nm.is_summarized_pruned_dir());
        assert_eq!(nm.effective_size(), 900_000);
        assert_eq!(nm.descendant_files, 12_000);

        let root = index.get_by_path(Path::new("/root")).unwrap();
        assert_eq!(root.subtree_size, 1_550_000);
        assert_eq!(root.descendant_files, 12_003);
        // node_modules (900k) 应自动跃升为 root 首个子节点
        assert_eq!(index.get(root.children[0]).unwrap().name, "node_modules");

        // rebuild_aggregates 必须 100% 保留重型目录的汇总体积与计数
        index.rebuild_aggregates();
        let root_after = index.get_by_path(Path::new("/root")).unwrap();
        assert_eq!(root_after.subtree_size, 1_550_000);
        assert_eq!(root_after.descendant_files, 12_003);
    }
}
