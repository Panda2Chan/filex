use std::path::Path;

use filex_protocol::{DiskVolumeInfo, StorageNode, StorageOverview};
use sysinfo::Disks;

use crate::tree::FileIndex;

/// 获取本机全部挂载磁盘分区的容量信息
pub fn list_disk_volumes() -> Vec<DiskVolumeInfo> {
    let disks = Disks::new_with_refreshed_list();
    let mut volumes: Vec<DiskVolumeInfo> = disks
        .list()
        .iter()
        .filter(|d| d.total_space() > 0)
        .map(|d| {
            let total = d.total_space();
            let available = d.available_space();
            let used = total.saturating_sub(available);
            let mount = d.mount_point().to_string_lossy().into_owned();
            let name = {
                let raw = d.name().to_string_lossy().into_owned();
                if raw.is_empty() {
                    mount.clone()
                } else {
                    raw
                }
            };
            DiskVolumeInfo {
                name,
                mount_point: mount,
                file_system: d.file_system().to_string_lossy().into_owned(),
                total_bytes: total,
                available_bytes: available,
                used_bytes: used,
            }
        })
        .collect();

    volumes.sort_by(|a, b| a.mount_point.cmp(&b.mount_point));
    volumes
}

/// 查询指定目录或索引根目录的体积占用明细（支持按体积钻取）
pub fn inspect_storage(
    index: &FileIndex,
    target_path: Option<&str>,
    limit: usize,
) -> StorageOverview {
    let disks = list_disk_volumes();
    let limit = limit.clamp(1, 200);

    // 解析目标节点：若未指定路径且仅有单根，直接进入根目录
    let target_node = match target_path.map(str::trim).filter(|s| !s.is_empty()) {
        Some(p) => index.get_by_path(Path::new(p)),
        None if index.root_ids().len() == 1 => index.get(index.root_ids()[0]),
        None => None,
    };

    if let Some(node) = target_node {
        let total_size = node.effective_size();
        let current_path_buf = index.resolve_path(node.id);
        let children = if node.is_summarized_pruned_dir() {
            // 用户显式钻入重型依赖目录（如 node_modules / target）时按需现算其一级子项大小，
            // 既保 WizTree 级下钻体验，又不在常驻内存中囤积数百万碎文件节点
            inspect_pruned_dir_children(&current_path_buf, total_size, limit)
        } else {
            node.children
                .iter()
                .filter_map(|&cid| index.get(cid))
                .take(limit)
                .map(|child| {
                    let size = child.effective_size();
                    StorageNode {
                        id: child.id as u64,
                        name: child.name.clone(),
                        path: index.resolve_path(child.id).to_string_lossy().into_owned(),
                        kind: child.kind,
                        size,
                        share_of_parent: ratio(size, total_size),
                        file_count: if child.is_dir() {
                            child.descendant_files as u64
                        } else {
                            1
                        },
                        dir_count: child.descendant_dirs as u64,
                    }
                })
                .collect()
        };

        let parent_path = node
            .parent
            .map(|pid| index.resolve_path(pid).to_string_lossy().into_owned());

        return StorageOverview {
            current_path: current_path_buf.to_string_lossy().into_owned(),
            parent_path,
            total_size,
            children,
            disks,
        };
    }

    // 若目标路径位于重型剪枝目录内部（尚未驻留内存树），支持按需继续下钻查看子包明细
    if let Some(raw_target) = target_path.map(str::trim).filter(|s| !s.is_empty()) {
        let target_pb = Path::new(raw_target);
        if target_pb.is_dir() {
            let (total_size, _, _) = crate::scanner::compute_dir_summary(target_pb);
            let children = inspect_pruned_dir_children(target_pb, total_size, limit);
            let parent_path = target_pb
                .parent()
                .map(|p| p.to_string_lossy().into_owned());
            return StorageOverview {
                current_path: target_pb.to_string_lossy().into_owned(),
                parent_path,
                total_size,
                children,
                disks,
            };
        }
    }

    // 多根或空索引视图：聚合展示所有已索引根目录
    let total_size: u64 = index
        .root_ids()
        .iter()
        .filter_map(|&rid| index.get(rid))
        .map(|n| n.effective_size())
        .sum();

    let mut roots: Vec<StorageNode> = index
        .root_ids()
        .iter()
        .filter_map(|&rid| index.get(rid))
        .map(|root| {
            let size = root.effective_size();
            StorageNode {
                id: root.id as u64,
                name: root.name.clone(),
                path: index.resolve_path(root.id).to_string_lossy().into_owned(),
                kind: root.kind,
                size,
                share_of_parent: ratio(size, total_size),
                file_count: root.descendant_files as u64,
                dir_count: root.descendant_dirs as u64,
            }
        })
        .collect();

    roots.sort_by(|a, b| b.size.cmp(&a.size));
    roots.truncate(limit);

    StorageOverview {
        current_path: "已索引位置".into(),
        parent_path: None,
        total_size,
        children: roots,
        disks,
    }
}

fn inspect_pruned_dir_children(dir: &Path, parent_total: u64, limit: usize) -> Vec<StorageNode> {
    use filex_protocol::EntryKind;
    use rayon::prelude::*;

    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let entries: Vec<_> = read_dir.flatten().collect();

    let mut nodes: Vec<StorageNode> = entries
        .par_iter()
        .enumerate()
        .filter_map(|(idx, entry)| {
            let path = entry.path();
            let ft = entry.file_type().ok()?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let (kind, size, file_count, dir_count) = if ft.is_symlink() {
                let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                (EntryKind::Symlink, sz, 1u64, 0u64)
            } else if ft.is_dir() {
                let (bytes, files, dirs) = crate::scanner::compute_dir_summary(&path);
                (EntryKind::Directory, bytes, files as u64, dirs as u64)
            } else {
                let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                (EntryKind::File, sz, 1u64, 0u64)
            };
            Some(StorageNode {
                id: (1u64 << 62) | idx as u64,
                name,
                path: path.to_string_lossy().into_owned(),
                kind,
                size,
                share_of_parent: 0.0,
                file_count,
                dir_count,
            })
        })
        .collect();

    let effective_total = parent_total.max(nodes.iter().map(|n| n.size).sum::<u64>());
    for node in &mut nodes {
        node.share_of_parent = ratio(node.size, effective_total);
    }
    nodes.sort_unstable_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
    nodes.truncate(limit);
    nodes
}

fn ratio(part: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (part as f64 / total as f64).clamp(0.0, 1.0) as f32
    }
}
