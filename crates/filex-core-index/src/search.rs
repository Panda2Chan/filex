use std::cmp::Ordering;
use std::time::Instant;

use filex_protocol::{EntryKind, SearchHit, SearchQuery, SearchResponse, SortBy};
use rayon::prelude::*;

use crate::frecency::FrecencyStore;
use crate::tree::{now_unix_ms, FileIndex, FileNode};

/// 体积过滤条件
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SizeConstraint {
    Gt(u64),
    Gte(u64),
    Lt(u64),
    Lte(u64),
    Eq(u64),
}

impl SizeConstraint {
    #[inline]
    pub fn matches(&self, size: u64) -> bool {
        match *self {
            Self::Gt(v) => size > v,
            Self::Gte(v) => size >= v,
            Self::Lt(v) => size < v,
            Self::Lte(v) => size <= v,
            Self::Eq(v) => size == v,
        }
    }
}

/// 解析后的结构化查询条件
#[derive(Debug, Clone, Default)]
pub struct ParsedQuery {
    pub terms: Vec<String>,
    pub extensions: Vec<String>,
    pub path_terms: Vec<String>,
    pub kind_filter: Option<EntryKind>,
    pub size_constraints: Vec<SizeConstraint>,
}

impl ParsedQuery {
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.extensions.is_empty()
            && self.path_terms.is_empty()
            && self.kind_filter.is_none()
            && self.size_constraints.is_empty()
    }
}

/// 解析类 Everything 搜索语法：
/// - `ext:exe` 或 `ext:png,jpg`
/// - `type:dir` / `type:folder` / `type:file`
/// - `size:>100mb` / `size:>=1gb` / `size:<500kb`
/// - `path:downloads`
/// - 其余空格分隔词作为名称匹配关键词（AND 关系）
pub fn parse_query(raw: &str) -> ParsedQuery {
    let mut parsed = ParsedQuery::default();
    for token in raw.split_whitespace() {
        let lower = token.to_lowercase();
        if let Some(ext_val) = lower.strip_prefix("ext:") {
            for ext in ext_val.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                parsed.extensions.push(ext.trim_start_matches('.').to_string());
            }
            continue;
        }
        if let Some(type_val) = lower.strip_prefix("type:") {
            match type_val {
                "dir" | "folder" | "d" => parsed.kind_filter = Some(EntryKind::Directory),
                "file" | "f" => parsed.kind_filter = Some(EntryKind::File),
                _ => {}
            }
            continue;
        }
        if let Some(path_val) = lower.strip_prefix("path:") {
            if !path_val.is_empty() {
                parsed.path_terms.push(path_val.to_string());
            }
            continue;
        }
        if let Some(size_val) = lower.strip_prefix("size:") {
            if let Some(constraint) = parse_size_constraint(size_val) {
                parsed.size_constraints.push(constraint);
                continue;
            }
        }
        parsed.terms.push(lower);
    }
    parsed
}

fn parse_size_constraint(input: &str) -> Option<SizeConstraint> {
    let (ctor, rest): (fn(u64) -> SizeConstraint, &str) = if let Some(r) = input.strip_prefix(">=")
    {
        (SizeConstraint::Gte, r)
    } else if let Some(r) = input.strip_prefix("<=") {
        (SizeConstraint::Lte, r)
    } else if let Some(r) = input.strip_prefix('>') {
        (SizeConstraint::Gt, r)
    } else if let Some(r) = input.strip_prefix('<') {
        (SizeConstraint::Lt, r)
    } else if let Some(r) = input.strip_prefix('=') {
        (SizeConstraint::Eq, r)
    } else {
        (SizeConstraint::Gte, input)
    };

    parse_human_size(rest).map(ctor)
}

fn parse_human_size(raw: &str) -> Option<u64> {
    let s = raw.trim().to_lowercase();
    if s.is_empty() {
        return None;
    }
    let split_idx = s
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(s.len());
    let num: f64 = s[..split_idx].parse().ok()?;
    if !num.is_finite() || num < 0.0 {
        return None;
    }
    let unit = s[split_idx..].trim();
    let multiplier: f64 = match unit {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((num * multiplier) as u64)
}

impl FileIndex {
    /// 执行极速内存搜索，返回带体积占比的命中列表
    pub fn search(&self, query: &SearchQuery) -> SearchResponse {
        self.search_with_frecency(query, None)
    }

    /// 执行结合本地 Frecency 智能习惯加权的极速内存搜索
    pub fn search_with_frecency(
        &self,
        query: &SearchQuery,
        frecency: Option<&FrecencyStore>,
    ) -> SearchResponse {
        let start = Instant::now();
        let parsed = parse_query(&query.raw);
        let limit = query.limit.clamp(1, 500);
        let query_lower = query.raw.trim().to_lowercase();
        let frecency_names = frecency
            .filter(|f| !f.is_empty())
            .map(FrecencyStore::tracked_match_names);
        let now_ms = if frecency_names.is_some() {
            now_unix_ms()
        } else {
            0
        };

        let effective_sort = if parsed.is_empty() && query.sort_by == SortBy::Relevance {
            SortBy::SizeDesc
        } else {
            query.sort_by
        };

        let eval_node = |node: &FileNode| -> Option<(u32, u32)> {
            if node.deleted {
                return None;
            }
            if let Some(kind) = parsed.kind_filter {
                if node.kind != kind {
                    return None;
                }
            }
            if !parsed.extensions.is_empty() {
                let ext = node.extension_lower.as_deref()?;
                if !parsed.extensions.iter().any(|e| e == ext) {
                    return None;
                }
            }
            let size = node.effective_size();
            for constraint in &parsed.size_constraints {
                if !constraint.matches(size) {
                    return None;
                }
            }

            let mut score = if parsed.terms.is_empty() { 100u32 } else { 0u32 };
            for term in &parsed.terms {
                let term_score = score_name_match(&node.name_lower, term)?;
                score = score.saturating_add(term_score);
            }

            let mut resolved_path_cache: Option<String> = None;
            if !parsed.path_terms.is_empty() {
                let full_str = self.resolve_path(node.id).to_string_lossy().into_owned();
                let full_lower = full_str.to_lowercase();
                for pterm in &parsed.path_terms {
                    if !full_lower.contains(pterm.as_str()) {
                        return None;
                    }
                }
                resolved_path_cache = Some(full_str);
                score = score.saturating_add(40);
            }

            // 同分情况下轻微偏好目录，便于快速定位
            if node.is_dir() && !parsed.terms.is_empty() {
                score = score.saturating_add(8);
            }

            // 叠加 Frecency 历史偏好权重：先用基名集合 O(1) 预过滤，仅对极少数可能命中的节点拼装完整路径
            if let (Some(store), Some(tracked_names)) = (frecency, frecency_names.as_ref()) {
                if tracked_names.contains(node.name_lower.as_str()) {
                    let full_str = resolved_path_cache.unwrap_or_else(|| {
                        self.resolve_path(node.id).to_string_lossy().into_owned()
                    });
                    let boost = store.score_boost_at(&full_str, &query_lower, now_ms);
                    score = score.saturating_add(boost);
                }
            }

            Some((node.id, score))
        };

        let cmp = |&(id_a, score_a): &(u32, u32), &(id_b, score_b): &(u32, u32)| {
            let a = &self.nodes[id_a as usize];
            let b = &self.nodes[id_b as usize];
            compare_hits(a, score_a, b, score_b, effective_sort)
        };
        let prune_threshold = limit.saturating_mul(8).max(64);

        // 单遍扫描同时统计有效节点数、总命中数与 Top-K 候选（避免百万级分配与 O(N log N) 全量排序）
        let (indexed_entries, total_matched, mut top_candidates) = if self.nodes.len() >= 20_000 {
            self.nodes
                .par_iter()
                .fold(
                    || (0usize, 0usize, Vec::<(u32, u32)>::with_capacity(prune_threshold)),
                    |mut acc, node| {
                        if node.deleted {
                            return acc;
                        }
                        acc.0 += 1;
                        if let Some(hit) = eval_node(node) {
                            acc.1 += 1;
                            acc.2.push(hit);
                            if acc.2.len() >= prune_threshold {
                                trim_top_k(&mut acc.2, limit, &cmp);
                            }
                        }
                        acc
                    },
                )
                .reduce(
                    || (0usize, 0usize, Vec::new()),
                    |mut a, mut b| {
                        a.0 += b.0;
                        a.1 += b.1;
                        if a.2.len() < b.2.len() {
                            std::mem::swap(&mut a.2, &mut b.2);
                        }
                        a.2.extend(b.2);
                        if a.2.len() >= prune_threshold {
                            trim_top_k(&mut a.2, limit, &cmp);
                        }
                        a
                    },
                )
        } else {
            let mut live = 0usize;
            let mut matched = 0usize;
            let mut top = Vec::with_capacity(prune_threshold.min(self.nodes.len()));
            for node in &self.nodes {
                if node.deleted {
                    continue;
                }
                live += 1;
                if let Some(hit) = eval_node(node) {
                    matched += 1;
                    top.push(hit);
                    if top.len() >= prune_threshold {
                        trim_top_k(&mut top, limit, &cmp);
                    }
                }
            }
            (live, matched, top)
        };

        trim_top_k(&mut top_candidates, limit, &cmp);
        top_candidates.sort_unstable_by(&cmp);

        let hits = top_candidates
            .into_iter()
            .take(limit)
            .map(|(id, score)| self.build_hit(id, score))
            .collect();

        SearchResponse {
            hits,
            total_matched,
            elapsed_us: start.elapsed().as_micros() as u64,
            indexed_entries,
        }
    }

    fn build_hit(&self, id: u32, score: u32) -> SearchHit {
        let node = &self.nodes[id as usize];
        let size = node.effective_size();
        let parent_size = node
            .parent
            .and_then(|pid| self.get(pid))
            .map(|p| p.effective_size())
            .unwrap_or(size);
        let parent_size_ratio = if parent_size > 0 {
            (size as f64 / parent_size as f64).clamp(0.0, 1.0) as f32
        } else {
            0.0
        };

        SearchHit {
            id: node.id as u64,
            name: node.name.clone(),
            path: self.resolve_path(node.id).to_string_lossy().into_owned(),
            parent_path: self.resolve_parent_path(node.id),
            kind: node.kind,
            size,
            direct_children: node.children.len() as u32,
            descendant_count: node.descendant_files as u64 + node.descendant_dirs as u64,
            modified_unix_ms: node.modified_unix_ms,
            extension: node.extension_lower.clone(),
            score,
            parent_size_ratio,
        }
    }
}

#[inline]
fn trim_top_k(
    buf: &mut Vec<(u32, u32)>,
    limit: usize,
    cmp: &impl Fn(&(u32, u32), &(u32, u32)) -> Ordering,
) {
    if buf.len() > limit {
        buf.select_nth_unstable_by(limit, cmp);
        buf.truncate(limit);
    }
}

fn compare_hits(
    a: &FileNode,
    score_a: u32,
    b: &FileNode,
    score_b: u32,
    sort_by: SortBy,
) -> Ordering {
    match sort_by {
        SortBy::Relevance => score_b
            .cmp(&score_a)
            .then_with(|| b.effective_size().cmp(&a.effective_size()))
            .then_with(|| a.name_lower.len().cmp(&b.name_lower.len()))
            .then_with(|| a.name_lower.cmp(&b.name_lower))
            .then_with(|| a.id.cmp(&b.id)),
        SortBy::SizeDesc => b
            .effective_size()
            .cmp(&a.effective_size())
            .then_with(|| score_b.cmp(&score_a))
            .then_with(|| a.name_lower.cmp(&b.name_lower))
            .then_with(|| a.id.cmp(&b.id)),
        SortBy::SizeAsc => a
            .effective_size()
            .cmp(&b.effective_size())
            .then_with(|| score_b.cmp(&score_a))
            .then_with(|| a.name_lower.cmp(&b.name_lower))
            .then_with(|| a.id.cmp(&b.id)),
        SortBy::ModifiedDesc => b
            .modified_unix_ms
            .unwrap_or(0)
            .cmp(&a.modified_unix_ms.unwrap_or(0))
            .then_with(|| score_b.cmp(&score_a))
            .then_with(|| a.name_lower.cmp(&b.name_lower))
            .then_with(|| a.id.cmp(&b.id)),
        SortBy::NameAsc => a
            .name_lower
            .cmp(&b.name_lower)
            .then_with(|| score_b.cmp(&score_a))
            .then_with(|| a.id.cmp(&b.id)),
    }
}

/// 对文件名执行分层打分：精确命中 > 前缀命中 > 子串命中 > 子序列模糊命中
fn score_name_match(name_lower: &str, term: &str) -> Option<u32> {
    if name_lower == term {
        return Some(1000);
    }
    if name_lower.starts_with(term) {
        let len_bonus = 60u32.saturating_sub((name_lower.len() - term.len()).min(60) as u32);
        return Some(750 + len_bonus);
    }
    if let Some(pos) = name_lower.find(term) {
        // 位于分隔符（- / _ / 空格 / .）后给予额外权重
        let boundary_bonus = if pos > 0 {
            let prev = name_lower.as_bytes()[pos - 1];
            if matches!(prev, b'-' | b'_' | b' ' | b'.') {
                80
            } else {
                0
            }
        } else {
            80
        };
        let pos_penalty = (pos.min(120) as u32) * 2;
        return Some(500u32.saturating_add(boundary_bonus).saturating_sub(pos_penalty));
    }

    // 子序列模糊匹配（例如 `vsc` -> `visual studio code`）
    fuzzy_subsequence_score(name_lower, term)
}

fn fuzzy_subsequence_score(haystack: &str, needle: &str) -> Option<u32> {
    let mut h_chars = haystack.chars().enumerate();
    let mut consecutive = 0u32;
    let mut last_idx: Option<usize> = None;
    let mut score = 160u32;

    for nc in needle.chars() {
        let mut found = None;
        for (idx, hc) in h_chars.by_ref() {
            if hc == nc {
                found = Some(idx);
                break;
            }
        }
        let idx = found?;
        if let Some(prev) = last_idx {
            if idx == prev + 1 {
                consecutive += 1;
                score = score.saturating_add(25 + consecutive * 5);
            } else {
                consecutive = 0;
                score = score.saturating_sub(((idx - prev).min(10)) as u32);
            }
        } else if idx == 0 {
            score = score.saturating_add(40);
        }
        last_idx = Some(idx);
    }

    Some(score.max(10))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::tree::RawEntry;

    #[test]
    fn parses_everything_style_filters() {
        let q = parse_query("chrome ext:exe,dll size:>50mb type:file path:program");
        assert_eq!(q.terms, vec!["chrome"]);
        assert_eq!(q.extensions, vec!["exe", "dll"]);
        assert_eq!(q.kind_filter, Some(EntryKind::File));
        assert_eq!(q.path_terms, vec!["program"]);
        assert_eq!(
            q.size_constraints,
            vec![SizeConstraint::Gt(50 * 1024 * 1024)]
        );
    }

    #[test]
    fn searches_by_fuzzy_and_directory_size() {
        let index = FileIndex::build_from_entries(
            vec![PathBuf::from("/disk")],
            vec![
                RawEntry {
                    path: PathBuf::from("/disk"),
                    parent_path: None,
                    name: "/disk".into(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: None,
                },
                RawEntry {
                    path: PathBuf::from("/disk/VisualStudioCode"),
                    parent_path: Some(PathBuf::from("/disk")),
                    name: "VisualStudioCode".into(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: None,
                },
                RawEntry {
                    path: PathBuf::from("/disk/VisualStudioCode/Code.exe"),
                    parent_path: Some(PathBuf::from("/disk/VisualStudioCode")),
                    name: "Code.exe".into(),
                    kind: EntryKind::File,
                    own_size: 180 * 1024 * 1024,
                    modified_unix_ms: None,
                },
            ],
            "test",
            1,
        );

        let resp = index.search(&SearchQuery {
            raw: "vsc type:dir size:>100mb".into(),
            limit: 10,
            sort_by: SortBy::Relevance,
        });
        assert_eq!(resp.hits.len(), 1);
        assert_eq!(resp.hits[0].name, "VisualStudioCode");
        assert_eq!(resp.hits[0].size, 180 * 1024 * 1024);
    }

    #[test]
    fn searches_chinese_filename_by_substring_fuzzy_and_ext() {
        let index = FileIndex::build_from_entries(
            vec![PathBuf::from("/Users/demo/Downloads")],
            vec![
                RawEntry {
                    path: PathBuf::from("/Users/demo/Downloads"),
                    parent_path: None,
                    name: "/Users/demo/Downloads".into(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: None,
                },
                RawEntry {
                    path: PathBuf::from("/Users/demo/Downloads/胖陈小铺广告素材.jpeg"),
                    parent_path: Some(PathBuf::from("/Users/demo/Downloads")),
                    name: "胖陈小铺广告素材.jpeg".into(),
                    kind: EntryKind::File,
                    own_size: 2_400_000,
                    modified_unix_ms: None,
                },
            ],
            "test",
            1,
        );

        for q in ["胖陈", "广告素材", "胖铺素", "素材 ext:jpeg"] {
            let resp = index.search(&SearchQuery {
                raw: q.into(),
                limit: 10,
                sort_by: SortBy::Relevance,
            });
            assert_eq!(resp.hits.len(), 1, "查询 {q} 未命中中文文件");
            assert_eq!(resp.hits[0].name, "胖陈小铺广告素材.jpeg");
        }
    }

    #[test]
    fn frecency_prefilter_boosts_only_exact_path_including_roots() {
        let root = PathBuf::from("/Users/demo/Downloads");
        let dir_a = root.join("a");
        let dir_b = root.join("b");
        let file_a = dir_a.join("report.pdf");
        let file_b = dir_b.join("report.pdf");

        let index = FileIndex::build_from_entries(
            vec![root.clone()],
            vec![
                RawEntry {
                    path: root.clone(),
                    parent_path: None,
                    name: root.to_string_lossy().into_owned(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: None,
                },
                RawEntry {
                    path: dir_a.clone(),
                    parent_path: Some(root.clone()),
                    name: "a".into(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: None,
                },
                RawEntry {
                    path: dir_b.clone(),
                    parent_path: Some(root.clone()),
                    name: "b".into(),
                    kind: EntryKind::Directory,
                    own_size: 0,
                    modified_unix_ms: None,
                },
                RawEntry {
                    path: file_a,
                    parent_path: Some(dir_a),
                    name: "report.pdf".into(),
                    kind: EntryKind::File,
                    own_size: 5_000,
                    modified_unix_ms: None,
                },
                RawEntry {
                    path: file_b.clone(),
                    parent_path: Some(dir_b),
                    name: "report.pdf".into(),
                    kind: EntryKind::File,
                    own_size: 1_000,
                    modified_unix_ms: None,
                },
            ],
            "test",
            1,
        );

        let file_b_str = file_b.to_string_lossy().into_owned();
        let root_str = root.to_string_lossy().into_owned();
        let mut store = FrecencyStore::default();
        store.record_open(&file_b_str, Some("report"));
        store.record_open(&root_str, Some("downloads"));

        let resp = index.search_with_frecency(
            &SearchQuery {
                raw: "report".into(),
                limit: 10,
                sort_by: SortBy::Relevance,
            },
            Some(&store),
        );
        assert_eq!(resp.hits.len(), 2);
        // b/report.pdf 体积更小，但因 Frecency 精确路径加权排在第一位；同名 a/report.pdf 不应被误加权
        assert_eq!(resp.hits[0].path, file_b_str);
        assert!(resp.hits[0].score > resp.hits[1].score);

        let root_resp = index.search_with_frecency(
            &SearchQuery {
                raw: "downloads".into(),
                limit: 10,
                sort_by: SortBy::Relevance,
            },
            Some(&store),
        );
        assert_eq!(root_resp.hits.len(), 1);
        assert!(root_resp.hits[0].score > 600);
    }

    #[test]
    fn parallel_top_k_is_deterministic_and_exact_on_large_index() {
        let bench_root = PathBuf::from("/bench");
        let total_files = 25_000usize;
        let mut entries = Vec::with_capacity(total_files + 1);
        entries.push(RawEntry {
            path: bench_root.clone(),
            parent_path: None,
            name: "/bench".into(),
            kind: EntryKind::Directory,
            own_size: 0,
            modified_unix_ms: Some(1_700_000_000_000),
        });
        for i in 0..total_files {
            let name = if i == 12_345 {
                "胖陈小铺广告素材.jpeg".to_string()
            } else {
                format!("file_{i:05}.dat")
            };
            entries.push(RawEntry {
                path: bench_root.join(&name),
                parent_path: Some(bench_root.clone()),
                name,
                kind: EntryKind::File,
                own_size: (i as u64 + 1) * 10,
                modified_unix_ms: Some(1_700_000_000_000 + i as i64),
            });
        }

        let index = FileIndex::build_from_entries(vec![bench_root.clone()], entries, "test", 1);
        let mut store = FrecencyStore::default();
        store.record_open(&bench_root.join("胖陈小铺广告素材.jpeg").to_string_lossy(), Some("素材"));

        // 中文精确搜索不受大索引规模影响
        let zh_resp = index.search_with_frecency(
            &SearchQuery {
                raw: "素材".into(),
                limit: 80,
                sort_by: SortBy::Relevance,
            },
            Some(&store),
        );
        assert_eq!(zh_resp.total_matched, 1);
        assert_eq!(zh_resp.indexed_entries, total_files + 1);
        assert_eq!(zh_resp.hits[0].name, "胖陈小铺广告素材.jpeg");

        // 空查询按体积降序（默认）与按名称升序多次运行结果必须 100% 确定一致
        let empty_size_1 = index.search_with_frecency(
            &SearchQuery {
                raw: "".into(),
                limit: 20,
                sort_by: SortBy::Relevance,
            },
            Some(&store),
        );
        let empty_size_2 = index.search_with_frecency(
            &SearchQuery {
                raw: "".into(),
                limit: 20,
                sort_by: SortBy::Relevance,
            },
            Some(&store),
        );
        assert_eq!(empty_size_1.total_matched, total_files + 1);
        assert_eq!(empty_size_1.hits.len(), 20);
        assert_eq!(empty_size_1.hits[0].name, "/bench");
        assert_eq!(empty_size_1.hits[1].name, format!("file_{:05}.dat", total_files - 1));
        let ids1: Vec<u64> = empty_size_1.hits.iter().map(|h| h.id).collect();
        let ids2: Vec<u64> = empty_size_2.hits.iter().map(|h| h.id).collect();
        assert_eq!(ids1, ids2);

        let name_asc = index.search_with_frecency(
            &SearchQuery {
                raw: "".into(),
                limit: 5,
                sort_by: SortBy::NameAsc,
            },
            Some(&store),
        );
        assert_eq!(name_asc.hits[0].name, "/bench");
        assert_eq!(name_asc.hits[1].name, "file_00000.dat");
        assert_eq!(name_asc.hits[2].name, "file_00001.dat");
    }
}
