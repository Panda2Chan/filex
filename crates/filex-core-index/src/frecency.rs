//! 本地 Frecency（频次 + 时间衰减 + 查询词关联）智能排序引擎
//!
//! 越用越懂用户习惯：记录每次在 FileX 中打开的文件或应用及当时的查询词，
//! 下次搜索相同前缀时自动将最常打开的目标置顶，持久化保存在本地用户配置目录。

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::tree::now_unix_ms;

const MAX_TRACKED_ITEMS: usize = 2000;
const MAX_QUERIES_PER_ITEM: usize = 12;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrecencyEntry {
    pub open_count: u32,
    pub last_opened_unix_ms: i64,
    /// 记录在该查询词下选中此条目的次数（键为小写 trim 后的查询词）
    #[serde(default)]
    pub query_hits: HashMap<String, u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FrecencyStore {
    entries: HashMap<String, FrecencyEntry>,
}

impl FrecencyStore {
    /// 获取默认的本地持久化路径（跨平台零外部依赖）
    pub fn default_storage_path() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var("APPDATA")
                .ok()
                .map(|base| PathBuf::from(base).join("FileX").join("frecency.json"))
        }
        #[cfg(not(windows))]
        {
            std::env::var("HOME").ok().map(|home| {
                PathBuf::from(home)
                    .join(".config")
                    .join("filex")
                    .join("frecency.json")
            })
        }
    }

    pub fn load_from_file(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save_to_file(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?;
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    /// 记录一次打开行为（`key` 可为文件完整路径或 `app:<name>`）
    pub fn record_open(&mut self, key: &str, query: Option<&str>) {
        self.record_open_at(key, query, now_unix_ms());
    }

    pub fn record_open_at(&mut self, key: &str, query: Option<&str>, timestamp_ms: i64) {
        let normalized_key = normalize_key(key);
        if normalized_key.is_empty() {
            return;
        }

        let entry = self
            .entries
            .entry(normalized_key)
            .or_insert_with(|| FrecencyEntry {
                open_count: 0,
                last_opened_unix_ms: timestamp_ms,
                query_hits: HashMap::new(),
            });

        entry.open_count = entry.open_count.saturating_add(1);
        entry.last_opened_unix_ms = entry.last_opened_unix_ms.max(timestamp_ms);

        if let Some(q) = query.map(str::trim).filter(|s| s.len() >= 1 && s.len() <= 64) {
            let q_lower = q.to_lowercase();
            let counter = entry.query_hits.entry(q_lower).or_insert(0);
            *counter = counter.saturating_add(1);
            if entry.query_hits.len() > MAX_QUERIES_PER_ITEM {
                if let Some(min_k) = entry
                    .query_hits
                    .iter()
                    .min_by_key(|(_, &v)| v)
                    .map(|(k, _)| k.clone())
                {
                    entry.query_hits.remove(&min_k);
                }
            }
        }

        // 防止长期使用无限膨胀，按最近活跃度裁剪最冷条目
        if self.entries.len() > MAX_TRACKED_ITEMS {
            let mut ranked: Vec<(String, i64)> = self
                .entries
                .iter()
                .map(|(k, v)| (k.clone(), v.last_opened_unix_ms))
                .collect();
            ranked.sort_by_key(|(_, ts)| *ts);
            let remove_count = self.entries.len() - MAX_TRACKED_ITEMS;
            for (old_k, _) in ranked.into_iter().take(remove_count) {
                self.entries.remove(&old_k);
            }
        }
    }

    /// 计算该条目在当前查询词下的 Frecency 加权分（封顶 600，避免喧宾夺主）
    pub fn score_boost(&self, key: &str, query_lower: &str) -> u32 {
        self.score_boost_at(key, query_lower, now_unix_ms())
    }

    pub fn score_boost_at(&self, key: &str, query_lower: &str, now_ms: i64) -> u32 {
        let normalized_key = normalize_key(key);
        let Some(entry) = self.entries.get(&normalized_key) else {
            return 0;
        };

        let age_ms = now_ms.saturating_sub(entry.last_opened_unix_ms).max(0);
        let age_hours = age_ms as f64 / 3_600_000.0;
        let decay = if age_hours <= 1.0 {
            4.0
        } else if age_hours <= 24.0 {
            2.5
        } else if age_hours <= 24.0 * 7.0 {
            1.5
        } else if age_hours <= 24.0 * 30.0 {
            1.0
        } else {
            0.5
        };

        let base = ((entry.open_count as f64).ln_1p() * 75.0 * decay).min(280.0);

        let q = query_lower.trim();
        let mut query_bonus = 0.0;
        if !q.is_empty() {
            if let Some(&exact_hits) = entry.query_hits.get(q) {
                query_bonus = (180.0 + (exact_hits as f64).ln_1p() * 90.0).min(360.0);
            } else {
                // 若历史查询词以当前输入开头，给予平滑前缀加权
                let prefix_hits: u32 = entry
                    .query_hits
                    .iter()
                    .filter(|(hq, _)| hq.starts_with(q) || q.starts_with(hq.as_str()))
                    .map(|(_, &c)| c)
                    .sum();
                if prefix_hits > 0 {
                    query_bonus = (110.0 + (prefix_hits as f64).ln_1p() * 60.0).min(240.0);
                }
            }
        }

        ((base + query_bonus).round() as u32).min(600)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// 提取已记录路径的小写基名与归一化完整路径集合，供搜索引擎做 O(1) 预过滤，
    /// 避免在百万级节点搜索时对未命中的节点反复拼接完整路径。
    pub fn tracked_match_names(&self) -> HashSet<String> {
        let mut names = HashSet::with_capacity(self.entries.len().saturating_mul(2));
        for key in self.entries.keys() {
            names.insert(key.clone());
            let trimmed = key.trim_end_matches(['/', '\\']);
            if !trimmed.is_empty() {
                if trimmed.len() != key.len() {
                    names.insert(trimmed.to_string());
                }
                if let Some(base) = trimmed.rsplit(['/', '\\']).next() {
                    if !base.is_empty() {
                        names.insert(base.to_string());
                    }
                }
            }
        }
        names
    }
}

fn normalize_key(key: &str) -> String {
    key.trim().to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boosts_recent_and_query_matched_entries() {
        let mut store = FrecencyStore::default();
        let now = 1_750_000_000_000i64;
        let two_weeks_ago = now - 14 * 86_400_000;

        store.record_open_at("/apps/chrome", Some("chr"), now - 600_000);
        store.record_open_at("/apps/chrome", Some("chr"), now - 100_000);
        store.record_open_at("/apps/chromium", Some("chr"), two_weeks_ago);

        let chrome_score = store.score_boost_at("/apps/chrome", "chr", now);
        let chromium_score = store.score_boost_at("/apps/chromium", "chr", now);
        assert!(chrome_score > chromium_score);
        assert!(chrome_score >= 300);

        // 前缀匹配 `ch` 也应获得明显提权
        assert!(store.score_boost_at("/apps/chrome", "ch", now) > 150);
    }

    #[test]
    fn persists_and_reloads_frecency_store() {
        let tmp = std::env::temp_dir().join(format!("filex-frecency-{}.json", std::process::id()));
        let mut store = FrecencyStore::default();
        store.record_open("/work/report.md", Some("rep"));
        store.save_to_file(&tmp).unwrap();

        let loaded = FrecencyStore::load_from_file(&tmp);
        assert_eq!(loaded.len(), 1);
        assert!(loaded.score_boost("/work/report.md", "rep") > 0);
        let _ = std::fs::remove_file(&tmp);
    }
}
