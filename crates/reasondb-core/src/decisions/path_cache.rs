//! Reasoning-path cache: normalized query → selected node ids.
//!
//! Invalidated when the corpus version (document set fingerprint) changes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cache::Cache;

/// Fingerprint of a table's document set for path-cache invalidation.
pub fn corpus_version(table_id: &str, doc_fingerprints: &[(String, String)]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(table_id.as_bytes());
    let mut sorted = doc_fingerprints.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    for (doc_id, version) in sorted {
        hasher.update([0xff]);
        hasher.update(doc_id.as_bytes());
        hasher.update([0xff]);
        hasher.update(version.as_bytes());
    }
    hex::encode(hasher.finalize())
}

/// Normalize a query for path-cache lookup (lowercase, collapse whitespace).
pub fn normalize_query(query: &str) -> String {
    query
        .split_whitespace()
        .map(|t| t.to_lowercase())
        .collect::<Vec<_>>()
        .join(" ")
}

fn path_cache_key(corpus_version: &str, normalized_query: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(corpus_version.as_bytes());
    hasher.update([0xff]);
    hasher.update(normalized_query.as_bytes());
    hex::encode(hasher.finalize())
}

fn path_cache_key_doc(
    table_id: &str,
    doc_id: &str,
    doc_version: &str,
    normalized_query: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(table_id.as_bytes());
    hasher.update([0xff]);
    hasher.update(doc_id.as_bytes());
    hasher.update([0xff]);
    hasher.update(doc_version.as_bytes());
    hasher.update([0xff]);
    hasher.update(normalized_query.as_bytes());
    hex::encode(hasher.finalize())
}

/// Cached traversal outcome for a query against a corpus version.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CachedReasoningPath {
    pub selected_node_ids: Vec<String>,
    pub document_ids: Vec<String>,
}

/// In-process path cache with hit counters.
#[derive(Clone)]
pub struct PathCache {
    inner: Arc<Cache<CachedReasoningPath>>,
    /// Active corpus version; changing it effectively invalidates old keys
    /// (keys embed the version, so we also clear on bump for memory).
    corpus_version: Arc<RwLock<String>>,
    hits: Arc<AtomicU64>,
    misses: Arc<AtomicU64>,
}

impl PathCache {
    pub fn new(max_size: usize, ttl_secs: u64) -> Self {
        Self {
            inner: Arc::new(Cache::new(max_size, ttl_secs)),
            corpus_version: Arc::new(RwLock::new(String::new())),
            hits: Arc::new(AtomicU64::new(0)),
            misses: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_corpus_version(&self, version: impl Into<String>) {
        let version = version.into();
        let mut guard = self.corpus_version.write();
        if *guard != version {
            *guard = version;
            self.inner.clear();
        }
    }

    pub fn corpus_version(&self) -> String {
        self.corpus_version.read().clone()
    }

    pub fn get(&self, query: &str) -> Option<CachedReasoningPath> {
        let version = self.corpus_version.read().clone();
        if version.is_empty() {
            self.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let key = path_cache_key(&version, &normalize_query(query));
        if let Some(v) = self.inner.get(&key) {
            self.hits.fetch_add(1, Ordering::Relaxed);
            Some(v)
        } else {
            self.misses.fetch_add(1, Ordering::Relaxed);
            None
        }
    }

    pub fn insert(&self, query: &str, path: CachedReasoningPath) {
        let version = self.corpus_version.read().clone();
        if version.is_empty() {
            return;
        }
        let key = path_cache_key(&version, &normalize_query(query));
        self.inner.insert(key, path);
    }

    /// Look up a cached path for a specific document + version.
    ///
    /// Key includes table_id, doc_id, and doc_version so re-ingest of one
    /// document naturally misses without requiring a full corpus bump.
    pub fn get_doc(
        &self,
        query: &str,
        table_id: &str,
        doc_id: &str,
        doc_version: &str,
    ) -> Option<CachedReasoningPath> {
        if doc_version.is_empty() {
            self.misses.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        let key = path_cache_key_doc(table_id, doc_id, doc_version, &normalize_query(query));
        if let Some(v) = self.inner.get(&key) {
            self.hits.fetch_add(1, Ordering::Relaxed);
            Some(v)
        } else {
            self.misses.fetch_add(1, Ordering::Relaxed);
            None
        }
    }

    /// Insert a cached path keyed by document + version.
    pub fn insert_doc(
        &self,
        query: &str,
        table_id: &str,
        doc_id: &str,
        doc_version: &str,
        path: CachedReasoningPath,
    ) {
        if doc_version.is_empty() {
            return;
        }
        let key = path_cache_key_doc(table_id, doc_id, doc_version, &normalize_query(query));
        self.inner.insert(key, path);
    }

    pub fn invalidate(&self) {
        self.inner.clear();
        *self.corpus_version.write() = String::new();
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_collapses_whitespace_and_case() {
        assert_eq!(normalize_query("  Hello   WORLD "), "hello world");
    }

    #[test]
    fn corpus_version_changes_on_doc_update() {
        let a = corpus_version("tbl", &[("d1".into(), "v1".into())]);
        let b = corpus_version("tbl", &[("d1".into(), "v2".into())]);
        assert_ne!(a, b);
    }

    #[test]
    fn invalidation_on_corpus_bump() {
        let cache = PathCache::new(32, 60);
        cache.set_corpus_version("v1");
        cache.insert(
            "waiting period",
            CachedReasoningPath {
                selected_node_ids: vec!["n1".into()],
                document_ids: vec!["d1".into()],
            },
        );
        assert!(cache.get("Waiting  Period").is_some());
        cache.set_corpus_version("v2");
        assert!(cache.get("waiting period").is_none());
    }

    #[test]
    fn doc_scoped_keys_include_version() {
        let cache = PathCache::new(32, 60);
        cache.insert_doc(
            "waiting period",
            "tbl",
            "d1",
            "v1",
            CachedReasoningPath {
                selected_node_ids: vec!["n1".into()],
                document_ids: vec!["d1".into()],
            },
        );
        assert!(cache
            .get_doc("Waiting  Period", "tbl", "d1", "v1")
            .is_some());
        assert!(cache
            .get_doc("waiting period", "tbl", "d1", "v2")
            .is_none());
        cache.invalidate();
        assert!(cache
            .get_doc("waiting period", "tbl", "d1", "v1")
            .is_none());
    }
}
