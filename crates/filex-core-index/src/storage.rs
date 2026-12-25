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
        let children = node
            .children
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
                        child.descendant_files
                    } else {
                        1
                    },
                    dir_count: child.descendant_dirs,
                }
            })
            .collect();

        let parent_path = node
            .parent
            .map(|pid| index.resolve_path(pid).to_string_lossy().into_owned());

        return StorageOverview {
            current_path: index.resolve_path(node.id).to_string_lossy().into_owned(),
            parent_path,
            total_size,
            children,
            disks,
        };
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
                file_count: root.descendant_files,
                dir_count: root.descendant_dirs,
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

fn ratio(part: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (part as f64 / total as f64).clamp(0.0, 1.0) as f32
    }
}
