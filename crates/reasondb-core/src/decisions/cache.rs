//! In-process LRU (+ optional on-disk) cache for Decisions answers.
//!
//! Cache key = hash(model, question type, instructions, input).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::types::DecisionAnswer;
use crate::cache::Cache;

/// Stable hash of a single (model, question, input) decision lookup.
pub fn decision_cache_key(
    model: &str,
    question_type: &str,
    instructions: &str,
    input: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(model.as_bytes());
    hasher.update([0xff]);
    hasher.update(question_type.as_bytes());
    hasher.update([0xff]);
    hasher.update(instructions.as_bytes());
    hasher.update([0xff]);
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct DiskEntry {
    answer: DecisionAnswer,
    /// Unix epoch seconds when written.
    written_at: u64,
}

/// Decision answer cache with hit/miss counters for bench output.
#[derive(Clone)]
pub struct DecisionCache {
    inner: Arc<Cache<DecisionAnswer>>,
    disk_dir: Option<PathBuf>,
    ttl: Duration,
    hits: Arc<AtomicU64>,
    misses: Arc<AtomicU64>,
    /// Serialize disk writes lightly; lookups stay lock-free aside from LRU.
    disk_lock: Arc<Mutex<()>>,
}

impl DecisionCache {
    pub fn new(max_size: usize, ttl_secs: u64, disk_dir: Option<PathBuf>) -> Self {
        if let Some(ref dir) = disk_dir {
            let _ = fs::create_dir_all(dir);
        }
        Self {
            inner: Arc::new(Cache::new(max_size, ttl_secs)),
            disk_dir,
            ttl: Duration::from_secs(ttl_secs),
            hits: Arc::new(AtomicU64::new(0)),
            misses: Arc::new(AtomicU64::new(0)),
            disk_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn get(&self, key: &str) -> Option<DecisionAnswer> {
        if let Some(v) = self.inner.get(key) {
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Some(v);
        }
        if let Some(v) = self.load_disk(key) {
            self.inner.insert(key.to_string(), v.clone());
            self.hits.fetch_add(1, Ordering::Relaxed);
            return Some(v);
        }
        self.misses.fetch_add(1, Ordering::Relaxed);
        None
    }

    pub fn insert(&self, key: String, answer: DecisionAnswer) {
        self.inner.insert(key.clone(), answer.clone());
        self.store_disk(&key, &answer);
    }

    pub fn hits(&self) -> u64 {
        self.hits.load(Ordering::Relaxed)
    }

    pub fn misses(&self) -> u64 {
        self.misses.load(Ordering::Relaxed)
    }

    pub fn reset_counters(&self) {
        self.hits.store(0, Ordering::Relaxed);
        self.misses.store(0, Ordering::Relaxed);
    }

    pub fn clear(&self) {
        self.inner.clear();
        if let Some(ref dir) = self.disk_dir {
            let _guard = self.disk_lock.lock();
            if let Ok(entries) = fs::read_dir(dir) {
                for e in entries.flatten() {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }

    fn disk_path(&self, key: &str) -> Option<PathBuf> {
        self.disk_dir.as_ref().map(|d| d.join(format!("{key}.json")))
    }

    fn load_disk(&self, key: &str) -> Option<DecisionAnswer> {
        let path = self.disk_path(key)?;
        let _guard = self.disk_lock.lock();
        let bytes = fs::read(&path).ok()?;
        let entry: DiskEntry = serde_json::from_slice(&bytes).ok()?;
        let written = UNIX_EPOCH + Duration::from_secs(entry.written_at);
        if SystemTime::now()
            .duration_since(written)
            .ok()?
            .as_secs()
            > self.ttl.as_secs()
        {
            let _ = fs::remove_file(&path);
            return None;
        }
        Some(entry.answer)
    }

    fn store_disk(&self, key: &str, answer: &DecisionAnswer) {
        let Some(path) = self.disk_path(key) else {
            return;
        };
        let written_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let entry = DiskEntry {
            answer: answer.clone(),
            written_at,
        };
        let Ok(bytes) = serde_json::to_vec(&entry) else {
            return;
        };
        let _guard = self.disk_lock.lock();
        let _ = write_atomic(&path, &bytes);
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

/// Stats snapshot for traces / bench JSON.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DecisionCacheStats {
    pub hits: u64,
    pub misses: u64,
}

impl DecisionCache {
    pub fn stats(&self) -> DecisionCacheStats {
        DecisionCacheStats {
            hits: self.hits(),
            misses: self.misses(),
        }
    }
}

/// Used only to silence unused Instant import if disk TTL uses SystemTime.
#[allow(dead_code)]
fn _instant_ttl_check(started: Instant, ttl: Duration) -> bool {
    started.elapsed() <= ttl
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn cache_key_stable_and_distinct() {
        let a = decision_cache_key("m", "predicate", "Is X?", "input1");
        let b = decision_cache_key("m", "predicate", "Is X?", "input1");
        let c = decision_cache_key("m", "predicate", "Is X?", "input2");
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 64);
    }

    #[test]
    fn memory_hit_and_miss_counters() {
        let cache = DecisionCache::new(16, 60, None);
        let key = decision_cache_key("m", "predicate", "q", "in");
        assert!(cache.get(&key).is_none());
        assert_eq!(cache.misses(), 1);
        cache.insert(
            key.clone(),
            DecisionAnswer::Predicate {
                name: Some("rel".into()),
                probability: 0.9,
            },
        );
        let hit = cache.get(&key).unwrap();
        assert!((hit.probability().unwrap() - 0.9).abs() < f32::EPSILON);
        assert_eq!(cache.hits(), 1);
    }

    #[test]
    fn disk_persistence_round_trip() {
        let dir = tempdir().unwrap();
        let cache = DecisionCache::new(16, 3600, Some(dir.path().to_path_buf()));
        let key = decision_cache_key("m", "predicate", "q", "in");
        cache.insert(
            key.clone(),
            DecisionAnswer::Predicate {
                name: Some("rel".into()),
                probability: 0.42,
            },
        );
        // Clear memory; disk should still serve.
        cache.inner.clear();
        let hit = cache.get(&key).unwrap();
        assert!((hit.probability().unwrap() - 0.42).abs() < f32::EPSILON);
    }
}
