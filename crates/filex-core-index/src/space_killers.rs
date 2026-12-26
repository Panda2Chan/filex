//! 隐形空间杀手分析器：
//! 1. 全盘 Top 最大单文件（0 IO，直读内存索引）
//! 2. 常见开发/应用缓存黑洞目录快筛（自动去重嵌套子缓存）
//! 3. 两阶段零误报重复大文件猎手（按大小分桶 -> 首尾 8KB 采样 -> 流式 SHA-256 精确核验）

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Instant;

use filex_protocol::{
    CacheHotspot, DuplicateFileItem, DuplicateGroup, EntryKind, SpaceKillersReport, StorageNode,
};
use rayon::prelude::*;

use crate::tree::FileIndex;

/// 分析当前内存索引中的 Top 大文件、缓存黑洞目录与重复大文件
pub fn analyze_space_killers(
    index: &FileIndex,
    min_duplicate_bytes: u64,
    limit: usize,
) -> SpaceKillersReport {
    let start = Instant::now();
    let limit = limit.clamp(5, 100);
    let total_indexed_size = index.stats().total_size.max(1);

    // 1. 一次线性扫描收集 Top 大文件、缓存黑洞目录和按大小分桶的去重候选
    let mut file_candidates: Vec<(u32, u64)> = Vec::new();
    let mut cache_candidates: Vec<(u32, &'static str, u64)> = Vec::new();
    let mut size_buckets: HashMap<u64, Vec<u32>> = HashMap::new();

    for node in index.nodes() {
        if node.deleted {
            continue;
        }
        if node.is_dir() {
            if node.subtree_size >= 1024 * 1024 {
                if let Some(category) = classify_cache_dir(&node.name_lower) {
                    cache_candidates.push((node.id, category, node.subtree_size));
                }
            }
        } else if node.kind == EntryKind::File && node.own_size > 0 {
            file_candidates.push((node.id, node.own_size));
            if node.own_size >= min_duplicate_bytes {
                size_buckets.entry(node.own_size).or_default().push(node.id);
            }
        }
    }

    // Top 大单文件
    file_candidates.sort_unstable_by(|a, b| b.1.cmp(&a.1));
    let largest_files: Vec<StorageNode> = file_candidates
        .into_iter()
        .take(limit)
        .filter_map(|(id, size)| {
            let n = index.get(id)?;
            Some(StorageNode {
                id: id as u64,
                name: n.name.clone(),
                path: index.resolve_path(id).to_string_lossy().into_owned(),
                kind: EntryKind::File,
                size,
                share_of_parent: (size as f64 / total_indexed_size as f64).clamp(0.0, 1.0) as f32,
                file_count: 1,
                dir_count: 0,
            })
        })
        .collect();

    // 缓存黑洞目录（跳过祖先已经被标记为缓存黑洞的嵌套目录，避免双重计费）
    let cache_id_set: HashSet<u32> = cache_candidates.iter().map(|(id, _, _)| *id).collect();
    let mut filtered_caches: Vec<(u32, &'static str, u64)> = cache_candidates
        .into_iter()
        .filter(|&(id, _, _)| {
            let mut cursor = index.get(id).and_then(|n| n.parent);
            while let Some(pid) = cursor {
                if cache_id_set.contains(&pid) {
                    return false;
                }
                cursor = index.get(pid).and_then(|n| n.parent);
            }
            true
        })
        .collect();
    filtered_caches.sort_unstable_by(|a, b| b.2.cmp(&a.2));
    let total_cache_bytes: u64 = filtered_caches.iter().map(|(_, _, s)| *s).sum();
    let cache_hotspots: Vec<CacheHotspot> = filtered_caches
        .into_iter()
        .take(limit)
        .filter_map(|(id, category, size)| {
            let n = index.get(id)?;
            Some(CacheHotspot {
                id: id as u64,
                name: n.name.clone(),
                path: index.resolve_path(id).to_string_lossy().into_owned(),
                category: category.to_string(),
                size,
                file_count: n.descendant_files as u64,
            })
        })
        .collect();

    // 2. 两阶段重复大文件检测：先过滤单元素桶 -> 并行首尾采样 -> 精确流式 SHA-256
    let multi_buckets: Vec<(u64, Vec<(u32, PathBuf)>)> = size_buckets
        .into_iter()
        .filter(|(_, ids)| ids.len() >= 2)
        .map(|(sz, ids)| {
            let pairs = ids
                .into_iter()
                .map(|id| (id, index.resolve_path(id)))
                .collect();
            (sz, pairs)
        })
        .collect();

    let scanned_candidates: usize = multi_buckets.iter().map(|(_, v)| v.len()).sum();

    let mut duplicate_groups: Vec<DuplicateGroup> = multi_buckets
        .into_par_iter()
        .flat_map(|(size, items)| {
            // 第一步：首尾 8KB 快速采样剔除绝大多数非重复文件
            let mut sample_map: HashMap<u64, Vec<(u32, PathBuf)>> = HashMap::new();
            for (id, path) in items {
                if let Some(fp) = quick_sample_fingerprint(&path, size) {
                    sample_map.entry(fp).or_default().push((id, path));
                }
            }

            // 第二步：仅对采样碰撞的候选执行流式全文件 SHA-256 精确验证
            let mut exact_map: HashMap<[u8; 32], Vec<(u32, PathBuf)>> = HashMap::new();
            for (_, group) in sample_map {
                if group.len() < 2 {
                    continue;
                }
                for (id, path) in group {
                    if let Some(digest) = sha256_file(&path) {
                        exact_map.entry(digest).or_default().push((id, path));
                    }
                }
            }

            exact_map
                .into_iter()
                .filter(|(_, group)| group.len() >= 2)
                .map(|(digest, group)| {
                    let wasted_bytes = size.saturating_mul((group.len() - 1) as u64);
                    let files = group
                        .into_iter()
                        .map(|(id, path)| {
                            let node = index.get(id);
                            DuplicateFileItem {
                                name: node
                                    .map(|n| n.name.clone())
                                    .unwrap_or_else(|| {
                                        path.file_name()
                                            .and_then(|s| s.to_str())
                                            .unwrap_or_default()
                                            .to_string()
                                    }),
                                parent_path: index.resolve_parent_path(id),
                                path: path.to_string_lossy().into_owned(),
                                modified_unix_ms: node.and_then(|n| n.modified_unix_ms),
                            }
                        })
                        .collect();
                    DuplicateGroup {
                        hash_prefix: hex_prefix(&digest, 6),
                        size,
                        wasted_bytes,
                        files,
                    }
                })
                .collect::<Vec<_>>()
        })
        .collect();

    duplicate_groups.sort_unstable_by(|a, b| b.wasted_bytes.cmp(&a.wasted_bytes));
    let total_duplicate_wasted_bytes: u64 = duplicate_groups.iter().map(|g| g.wasted_bytes).sum();
    duplicate_groups.truncate(limit);

    SpaceKillersReport {
        largest_files,
        cache_hotspots,
        duplicate_groups,
        total_cache_bytes,
        total_duplicate_wasted_bytes,
        scanned_candidates,
        elapsed_ms: start.elapsed().as_millis() as u64,
    }
}

fn classify_cache_dir(name_lower: &str) -> Option<&'static str> {
    match name_lower {
        "node_modules" | ".pnpm" | "bower_components" | ".venv" | "venv" | "pods" => {
            Some("依赖目录")
        }
        "target" | "dist" | "build" | ".next" | ".nuxt" | ".turbo" | ".gradle" | "__pycache__"
        | "deriveddata" | "obj" => Some("开发构建产物"),
        ".cache" | "cache" | "caches" | "code cache" | "gpucache" | "shader_cache"
        | "shadercache" | "dxcache" => Some("应用缓存"),
        "temp" | "tmp" | "logs" | "crashdumps" | "crashpad" => Some("日志 / 临时目录"),
        _ => None,
    }
}

/// 读取文件首尾各 8KB 计算快速 FNV-1a 64-bit 指纹
fn quick_sample_fingerprint(path: &Path, size: u64) -> Option<u64> {
    const SAMPLE: usize = 8192;
    let mut file = File::open(path).ok()?;
    let mut buf = [0u8; SAMPLE];
    let mut hash = 0xcbf2_9ce4_8422_2325u64;

    let n1 = file.read(&mut buf).ok()?;
    hash = fnv1a_update(hash, &buf[..n1]);

    if size > SAMPLE as u64 {
        let tail_start = size.saturating_sub(SAMPLE as u64);
        file.seek(SeekFrom::Start(tail_start)).ok()?;
        let n2 = file.read(&mut buf).ok()?;
        hash = fnv1a_update(hash, &buf[..n2]);
    }
    Some(hash)
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn sha256_file(path: &Path) -> Option<[u8; 32]> {
    let mut file = File::open(path).ok()?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Some(hasher.finalize())
}

fn hex_prefix(digest: &[u8; 32], bytes: usize) -> String {
    let mut s = String::with_capacity(bytes * 2);
    for &b in digest.iter().take(bytes) {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// 零外部依赖的标准 FIPS 180-4 SHA-256 流式实现
struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buf_len: usize,
    total_bits: u64,
}

impl Sha256 {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c,
                0x1f83d9ab, 0x5be0cd19,
            ],
            buffer: [0u8; 64],
            buf_len: 0,
            total_bits: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.total_bits = self.total_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buffer[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buffer;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buffer[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn finalize(mut self) -> [u8; 32] {
        self.buffer[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buffer[self.buf_len..64].fill(0);
            let block = self.buffer;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buffer[self.buf_len..56].fill(0);
        self.buffer[56..64].copy_from_slice(&self.total_bits.to_be_bytes());
        let block = self.buffer;
        self.compress(&block);

        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ParallelWalkScanner, VolumeScanner};

    #[test]
    fn sha256_matches_fips_vector() {
        let mut h = Sha256::new();
        h.update(b"abc");
        let digest = h.finalize();
        let hex: String = digest.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn detects_duplicate_files_and_cache_hotspots() {
        let tmp = std::env::temp_dir().join(format!(
            "filex-killers-{}-{}",
            std::process::id(),
            crate::tree::now_unix_ms()
        ));
        let nm = tmp.join("node_modules");
        std::fs::create_dir_all(&nm).unwrap();

        let payload = vec![0x42u8; 2 * 1024 * 1024];
        std::fs::write(tmp.join("dup_a.bin"), &payload).unwrap();
        std::fs::write(tmp.join("dup_b.bin"), &payload).unwrap();
        std::fs::write(nm.join("bundle.js"), vec![0x61u8; 1_500_000]).unwrap();

        let index = ParallelWalkScanner::default().scan_roots(&[tmp.clone()]).unwrap();
        let report = analyze_space_killers(&index, 1024 * 1024, 10);

        assert_eq!(report.duplicate_groups.len(), 1);
        assert_eq!(report.duplicate_groups[0].files.len(), 2);
        assert_eq!(report.total_duplicate_wasted_bytes, 2 * 1024 * 1024);
        assert_eq!(report.cache_hotspots.len(), 1);
        assert_eq!(report.cache_hotspots[0].name, "node_modules");
        assert_eq!(report.cache_hotspots[0].category, "依赖目录");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
