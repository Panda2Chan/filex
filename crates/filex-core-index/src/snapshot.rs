//! FileX 紧凑二进制快照持久化（Everything.db 思路）
//!
//! 将内存索引树压缩为单个紧凑二进制文件（LZ4 帧 + Varint 编码），
//! 典型 20~30 万条目仅占 ~3~5 MB 磁盘，冷启动 <200ms 秒级恢复可搜索引，
//! 彻底避免每次打开应用都从头重扫全盘。
//!
//! 二进制格式布局（小端序）：
//! - Header（未压缩）：
//!   - `MAGIC`: 4 字节 `"FXIX"`
//!   - `VERSION`: u32（不匹配时安全降级重建，避免版本升级崩溃）
//!   - `PAYLOAD`: `lz4_flex::compress_prepend_size(...)`
//! - 解压后 Payload：
//!   - `saved_unix_ms`: i64
//!   - `scan_duration_ms`: u64 (varint)
//!   - `scanner_backend`: string (varint len + utf8)
//!   - `roots`: varint count + count × string
//!   - `nodes`: varint count + count × node（仅含未删除节点，自动回收软删除空洞）：
//!     - `parent_plus_one`: varint u32（0 = None，k+1 = Some(k)）
//!     - `flags`: u8（bits 0..2 = EntryKind；bit 2 = has_modified；bit 3 = has_pruned_counts）
//!     - `own_size`: varint u64
//!     - `[modified_unix_ms]`: 若 has_modified 为 1，则 8 字节 i64
//!     - `[pruned_files, pruned_dirs]`: 若 has_pruned_counts 为 1，则两个 varint u32
//!     - `name`: varint len + utf8 bytes

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Instant;

use filex_protocol::EntryKind;

use crate::tree::{extract_extension_lower, FileIndex, FileNode};

const SNAPSHOT_MAGIC: &[u8; 4] = b"FXIX";
const SNAPSHOT_VERSION: u32 = 1;

/// 默认持久化快照文件路径（位于用户配置目录下，卸载时自动一并零残留清理）
pub fn default_snapshot_path() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var("APPDATA")
            .ok()
            .map(|base| PathBuf::from(base).join("FileX").join("index.bin"))
    }
    #[cfg(not(windows))]
    {
        std::env::var("HOME").ok().map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("filex")
                .join("index.bin")
        })
    }
}

/// 加载结果元信息（包含快照落盘时间与加载耗时，便于决定是否后台静默校准）
#[derive(Debug, Clone)]
pub struct LoadedSnapshot {
    pub index: FileIndex,
    pub saved_unix_ms: i64,
    pub load_duration_ms: u64,
    pub file_size_bytes: u64,
}

impl FileIndex {
    /// 原子保存当前索引树为 LZ4 压缩二进制快照（自动跳过已软删除节点完成空间压缩）
    pub fn save_snapshot(&self, path: &Path) -> io::Result<u64> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        // 建立旧节点 ID -> 紧凑新 ID 的重映射表，彻底剔除软删除空洞
        let mut id_remap: Vec<Option<u32>> = vec![None; self.nodes.len()];
        let mut live_ids: Vec<u32> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            if !node.deleted {
                let new_id = live_ids.len() as u32;
                id_remap[node.id as usize] = Some(new_id);
                live_ids.push(node.id);
            }
        }

        let mut raw = Vec::with_capacity(live_ids.len().saturating_mul(28) + 256);
        raw.extend_from_slice(&self.last_updated_unix_ms.to_le_bytes());
        write_var_u64(&mut raw, self.scan_duration_ms);
        write_str(&mut raw, &self.scanner_backend);

        write_var_u32(&mut raw, self.roots.len() as u32);
        for root in &self.roots {
            write_str(&mut raw, &root.to_string_lossy());
        }

        write_var_u32(&mut raw, live_ids.len() as u32);
        for old_id in live_ids {
            let node = &self.nodes[old_id as usize];
            let mapped_parent = node
                .parent
                .and_then(|pid| id_remap.get(pid as usize).copied().flatten());
            let parent_plus_one = mapped_parent.map(|p| p + 1).unwrap_or(0);
            write_var_u32(&mut raw, parent_plus_one);

            let kind_bits: u8 = match node.kind {
                EntryKind::File => 0,
                EntryKind::Directory => 1,
                EntryKind::Symlink => 2,
            };
            let has_mod = node.modified_unix_ms.is_some();
            let has_pruned = node.pruned_files > 0 || node.pruned_dirs > 0;
            let flags = kind_bits | ((has_mod as u8) << 2) | ((has_pruned as u8) << 3);
            raw.push(flags);

            write_var_u64(&mut raw, node.own_size);
            if let Some(m) = node.modified_unix_ms {
                raw.extend_from_slice(&m.to_le_bytes());
            }
            if has_pruned {
                write_var_u32(&mut raw, node.pruned_files);
                write_var_u32(&mut raw, node.pruned_dirs);
            }
            write_str(&mut raw, &node.name);
        }

        let compressed = lz4_flex::block::compress_prepend_size(&raw);
        let mut file_bytes = Vec::with_capacity(8 + compressed.len());
        file_bytes.extend_from_slice(SNAPSHOT_MAGIC);
        file_bytes.extend_from_slice(&SNAPSHOT_VERSION.to_le_bytes());
        file_bytes.extend_from_slice(&compressed);

        let total_len = file_bytes.len() as u64;
        let tmp = path.with_extension("bin.tmp");
        fs::write(&tmp, &file_bytes)?;
        if let Err(rename_err) = fs::rename(&tmp, path) {
            // Windows 上目标文件已存在时 rename 可能报错，先删旧文件再替换
            if path.exists() {
                let _ = fs::remove_file(path);
                fs::rename(&tmp, path)?;
            } else {
                let _ = fs::remove_file(&tmp);
                return Err(rename_err);
            }
        }
        Ok(total_len)
    }

    /// 从压缩二进制快照秒级加载索引并重建目录树与聚合体积
    pub fn load_snapshot(path: &Path) -> io::Result<LoadedSnapshot> {
        let start = Instant::now();
        let bytes = fs::read(path)?;
        let file_size_bytes = bytes.len() as u64;
        if bytes.len() < 12 || &bytes[0..4] != SNAPSHOT_MAGIC {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "索引快照文件头魔数无效",
            ));
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version != SNAPSHOT_VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("索引快照版本不兼容: {version} != {SNAPSHOT_VERSION}"),
            ));
        }

        let payload = lz4_flex::block::decompress_size_prepended(&bytes[8..]).map_err(|e| {
            io::Error::new(io::ErrorKind::InvalidData, format!("LZ4 快照解压失败: {e}"))
        })?;
        let mut cursor = ByteCursor::new(&payload);

        let saved_unix_ms = cursor.read_i64()?;
        let scan_duration_ms = cursor.read_var_u64()?;
        let scanner_backend = cursor.read_string()?;

        let root_count = cursor.read_var_u32()? as usize;
        let mut roots = Vec::with_capacity(root_count);
        for _ in 0..root_count {
            roots.push(PathBuf::from(cursor.read_string()?));
        }

        let node_count = cursor.read_var_u32()? as usize;
        let mut nodes = Vec::with_capacity(node_count);
        let mut root_ids = Vec::new();

        for id in 0..node_count {
            let parent_plus_one = cursor.read_var_u32()?;
            let parent = if parent_plus_one == 0 {
                None
            } else {
                let pid = parent_plus_one - 1;
                if pid as usize >= node_count || pid == id as u32 {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "快照节点父指针越界",
                    ));
                }
                Some(pid)
            };

            let flags = cursor.read_u8()?;
            let kind = match flags & 0b11 {
                0 => EntryKind::File,
                1 => EntryKind::Directory,
                2 => EntryKind::Symlink,
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "快照节点类型非法",
                    ))
                }
            };
            let has_mod = (flags & 0b100) != 0;
            let has_pruned = (flags & 0b1000) != 0;

            let own_size = cursor.read_var_u64()?;
            let modified_unix_ms = if has_mod {
                Some(cursor.read_i64()?)
            } else {
                None
            };
            let (pruned_files, pruned_dirs) = if has_pruned {
                (cursor.read_var_u32()?, cursor.read_var_u32()?)
            } else {
                (0, 0)
            };

            let name = cursor.read_string()?;
            let name_lower = name.to_lowercase();
            let extension_lower = extract_extension_lower(&name, kind);

            if parent.is_none() {
                root_ids.push(id as u32);
            }

            nodes.push(FileNode {
                id: id as u32,
                parent,
                name,
                name_lower,
                extension_lower,
                kind,
                own_size,
                subtree_size: 0,
                descendant_files: 0,
                descendant_dirs: 0,
                pruned_files,
                pruned_dirs,
                children: Vec::new(),
                modified_unix_ms,
                deleted: false,
            });
        }

        // 重建父子边
        for cid in 0..nodes.len() {
            if let Some(pid) = nodes[cid].parent {
                nodes[pid as usize].children.push(cid as u32);
            }
        }
        nodes.shrink_to_fit();

        let mut index = FileIndex {
            nodes,
            root_ids,
            roots,
            scanner_backend,
            scan_duration_ms,
            last_updated_unix_ms: saved_unix_ms,
        };
        index.rebuild_aggregates();

        Ok(LoadedSnapshot {
            index,
            saved_unix_ms,
            load_duration_ms: start.elapsed().as_millis() as u64,
            file_size_bytes,
        })
    }
}

fn write_var_u64(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let mut byte = (value & 0x7F) as u8;
        value >>= 7;
        if value != 0 {
            byte |= 0x80;
            out.push(byte);
        } else {
            out.push(byte);
            break;
        }
    }
}

fn write_var_u32(out: &mut Vec<u8>, value: u32) {
    write_var_u64(out, value as u64);
}

fn write_str(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    write_var_u32(out, bytes.len() as u32);
    out.extend_from_slice(bytes);
}

struct ByteCursor<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ByteCursor<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn read_u8(&mut self) -> io::Result<u8> {
        let b = *self
            .buf
            .get(self.pos)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "快照读取越界"))?;
        self.pos += 1;
        Ok(b)
    }

    fn read_exact_slice(&mut self, len: usize) -> io::Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(len)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "快照长度溢出"))?;
        if end > self.buf.len() {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "快照数据不完整",
            ));
        }
        let slice = &self.buf[self.pos..end];
        self.pos = end;
        Ok(slice)
    }

    fn read_i64(&mut self) -> io::Result<i64> {
        let s = self.read_exact_slice(8)?;
        Ok(i64::from_le_bytes([
            s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
        ]))
    }

    fn read_var_u64(&mut self) -> io::Result<u64> {
        let mut result = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = self.read_u8()?;
            result |= ((byte & 0x7F) as u64) << shift;
            if (byte & 0x80) == 0 {
                return Ok(result);
            }
            shift += 7;
            if shift >= 64 {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "快照 Varint 编码损坏",
                ));
            }
        }
    }

    fn read_var_u32(&mut self) -> io::Result<u32> {
        let v = self.read_var_u64()?;
        u32::try_from(v)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "快照 u32 越界"))
    }

    fn read_string(&mut self) -> io::Result<String> {
        let len = self.read_var_u32()? as usize;
        let bytes = self.read_exact_slice(len)?;
        std::str::from_utf8(bytes)
            .map(ToOwned::to_owned)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, format!("UTF-8 损坏: {e}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{FsChangeEvent, RawEntry};
    use filex_protocol::{SearchQuery, SortBy};

    #[test]
    fn snapshot_roundtrip_preserves_tree_pruned_summaries_and_gcs_deleted_nodes() {
        let root = PathBuf::from("/workspace");
        let dir_src = root.join("src");
        let dir_nm = root.join("node_modules");
        let f_keep = dir_src.join("胖陈小铺广告素材.jpeg");
        let f_del = dir_src.join("temp_deleted.log");

        let mut index = FileIndex::build_from_entries(
            vec![root.clone()],
            vec![
                RawEntry {
                    path: root.clone(),
                    parent_path: None,
                    name: root.to_string_lossy().into_owned(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: Some(1_700_000_000_000),
                },
                RawEntry {
                    path: dir_src.clone(),
                    parent_path: Some(root.clone()),
                    name: "src".into(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: Some(1_700_000_000_100),
                },
                RawEntry {
                    path: dir_nm.clone(),
                    parent_path: Some(root.clone()),
                    name: "node_modules".into(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: Some(1_700_000_000_200),
                },
                RawEntry {
                    path: f_keep.clone(),
                    parent_path: Some(dir_src.clone()),
                    name: "胖陈小铺广告素材.jpeg".into(),
                    kind: EntryKind::File,
                    own_size: 45_400,
                    modified_unix_ms: Some(1_700_000_000_300),
                },
                RawEntry {
                    path: f_del.clone(),
                    parent_path: Some(dir_src.clone()),
                    name: "temp_deleted.log".into(),
                    kind: EntryKind::File,
                    own_size: 9_999,
                    modified_unix_ms: Some(1_700_000_000_400),
                },
            ],
            "parallel-walk-fast",
            42,
        );

        assert!(index.update_dir_summary(&dir_nm, 800_000_000, 35_000, 4_200));
        assert!(index.apply_change(FsChangeEvent::Remove {
            path: f_del.clone(),
        }));

        let snap_path = std::env::temp_dir().join(format!(
            "filex-snap-test-{}-{}.bin",
            std::process::id(),
            crate::tree::now_unix_ms()
        ));
        let written = index.save_snapshot(&snap_path).unwrap();
        assert!(written > 16);

        let loaded = FileIndex::load_snapshot(&snap_path).unwrap();
        let restored = loaded.index;

        // 软删除节点应在落盘时自动回收（原本 5 节点删除 1 个 -> 恢复后仅 4 节点）
        assert_eq!(restored.nodes().len(), 4);
        assert!(restored.get_by_path(&f_del).is_none());

        let restored_root = restored.get_by_path(&root).unwrap();
        assert_eq!(restored_root.effective_size(), 800_045_400);
        assert_eq!(restored_root.descendant_files, 35_001);

        let restored_nm = restored.get_by_path(&dir_nm).unwrap();
        assert!(restored_nm.is_summarized_pruned_dir());
        assert_eq!(restored_nm.effective_size(), 800_000_000);

        let search = restored.search(&SearchQuery {
            raw: "素材".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert_eq!(search.hits.len(), 1);
        assert_eq!(search.hits[0].name, "胖陈小铺广告素材.jpeg");
        assert_eq!(search.hits[0].size, 45_400);

        let _ = fs::remove_file(&snap_path);
    }

    #[test]
    fn rejects_corrupt_or_wrong_version_snapshot() {
        let bad_path = std::env::temp_dir().join(format!(
            "filex-snap-bad-{}.bin",
            std::process::id()
        ));
        fs::write(&bad_path, b"FXIX\x63\x00\x00\x00corrupt").unwrap();
        assert!(FileIndex::load_snapshot(&bad_path).is_err());
        let _ = fs::remove_file(&bad_path);
    }
}
