//! High-level Decisions helpers for REASON pipeline steps.

use std::sync::{Arc, OnceLock};
use std::time::Instant;

use tracing::{debug, warn};

use super::cache::DecisionCacheStats;
use super::client::DecisionsClient;
use super::concurrency::map_with_concurrency;
use super::config::{DecisionConfig, DecisionProviderKind};
use super::path_cache::{corpus_version, PathCache};
use super::types::DecisionQuestion;
use crate::error::Result;
use crate::llm::{LlmUsageAggregate, NodeSummary, TraversalDecision};

/// Stable instruction templates (kept first / constant for prompt caching).
pub const TRAVERSAL_INSTRUCTION: &str =
    "Is this section likely to contain the answer to the query?";
pub const SUFFICIENCY_INSTRUCTION: &str =
    "Do these passages contain enough information to answer the query?";
pub const EXPAND_GATE_INSTRUCTION: &str = "Do the retrieved passages answer the query?";

/// Process-wide shared Decisions service so caches survive across REASON requests.
static SHARED_DECISIONS: OnceLock<Option<Arc<DecisionsService>>> = OnceLock::new();

/// Shared service used by the REASON executor and search engine.
#[derive(Clone)]
pub struct DecisionsService {
    client: DecisionsClient,
    path_cache: Option<PathCache>,
}

impl DecisionsService {
    pub fn from_env() -> Option<Self> {
        let config = DecisionConfig::from_env();
        if !config.decisions_enabled() {
            return None;
        }
        if !config.has_credentials() {
            warn!(
                "REASONDB_DECISION_PROVIDER=decisions but no AI Gateway API key set; \
                 falling back to LLM decisions"
            );
            return None;
        }
        Some(Self::new(config))
    }

    pub fn new(config: DecisionConfig) -> Self {
        let path_cache = if config.path_cache_enabled {
            Some(PathCache::new(
                config.path_cache_size,
                config.path_cache_ttl_secs,
            ))
        } else {
            None
        };
        Self {
            client: DecisionsClient::from_config(config),
            path_cache,
        }
    }

    pub fn client(&self) -> &DecisionsClient {
        &self.client
    }

    pub fn config(&self) -> &DecisionConfig {
        self.client.config()
    }

    pub fn path_cache(&self) -> Option<&PathCache> {
        self.path_cache.as_ref()
    }

    /// Refresh path-cache corpus fingerprint from document (id, version) pairs.
    pub fn bump_corpus(&self, table_id: &str, docs: &[(String, String)]) {
        if let Some(pc) = &self.path_cache {
            pc.set_corpus_version(corpus_version(table_id, docs));
        }
    }

    /// Batch traversal: one Decisions call with a predicate per candidate.
    ///
    /// Returns `TraversalDecision`s sorted by probability descending, filtered
    /// by threshold / top-k / max_selections. On refusal or HTTP error the
    /// caller should fall back to the LLM path.
    pub async fn decide_traversal(
        &self,
        query: &str,
        current_context: &str,
        candidates: &[NodeSummary],
        max_selections: usize,
    ) -> Result<Vec<TraversalDecision>> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let cfg = self.config();
        let mut questions = Vec::with_capacity(candidates.len());
        for (i, c) in candidates.iter().enumerate() {
            // Per-candidate instructions stay after the shared evidence so the
            // stable prefix + query context remain a cacheable prefix.
            let instructions = format!(
                "{TRAVERSAL_INSTRUCTION}\nSection title: {}\nSection summary: {}",
                c.title, c.summary
            );
            questions.push(DecisionQuestion::predicate(format!("c{i}"), instructions));
        }

        let input = format!(
            "Query: {query}\nCurrent context: {current_context}\nEvaluate each section question."
        );

        let started = Instant::now();
        let answers = self.client.decide(&input, questions).await?;
        debug!(
            candidates = candidates.len(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "Decisions traversal batch complete"
        );

        if answers.iter().any(|a| a.is_refusal()) {
            return Err(crate::error::ReasonError::Reasoning(
                "Decisions API refused a traversal question".into(),
            ));
        }

        let mut scored: Vec<TraversalDecision> = candidates
            .iter()
            .zip(answers.iter())
            .filter_map(|(c, a)| {
                let p = a.probability()?;
                Some(TraversalDecision {
                    node_id: c.id.clone(),
                    confidence: p,
                    reasoning: format!("decisions predicate p={p:.3}"),
                })
            })
            .collect();

        scored.sort_by(|a, b| {
            b.confidence
                .partial_cmp(&a.confidence)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let threshold = cfg.traversal_threshold;
        scored.retain(|d| d.confidence >= threshold);

        let top_k = if cfg.traversal_top_k > 0 {
            cfg.traversal_top_k
        } else {
            max_selections
        };
        scored.truncate(top_k.min(max_selections).max(1));
        Ok(scored)
    }

    /// Sufficiency predicate over concatenated passage text.
    pub async fn check_sufficiency(&self, query: &str, passages: &str) -> Result<f32> {
        let input = format!("Query: {query}\n\nPassages:\n{passages}");
        let questions = vec![DecisionQuestion::predicate(
            "sufficient",
            SUFFICIENCY_INSTRUCTION,
        )];
        let answers = self.client.decide(&input, questions).await?;
        let ans = answers.first().ok_or_else(|| {
            crate::error::ReasonError::Reasoning("empty sufficiency answers".into())
        })?;
        if ans.is_refusal() {
            return Err(crate::error::ReasonError::Reasoning(
                "Decisions refused sufficiency question".into(),
            ));
        }
        ans.probability().ok_or_else(|| {
            crate::error::ReasonError::Reasoning("expected predicate probability".into())
        })
    }

    /// Expand-gate predicate: do passages already answer the query?
    /// Returns probability that they DO answer (high → skip expansion).
    pub async fn expand_gate(&self, query: &str, passages: &str) -> Result<f32> {
        let input = format!("Query: {query}\n\nRetrieved passages:\n{passages}");
        let questions = vec![DecisionQuestion::predicate(
            "answers",
            EXPAND_GATE_INSTRUCTION,
        )];
        let answers = self.client.decide(&input, questions).await?;
        let ans = answers.first().ok_or_else(|| {
            crate::error::ReasonError::Reasoning("empty expand-gate answers".into())
        })?;
        if ans.is_refusal() {
            return Err(crate::error::ReasonError::Reasoning(
                "Decisions refused expand-gate question".into(),
            ));
        }
        ans.probability().ok_or_else(|| {
            crate::error::ReasonError::Reasoning("expected predicate probability".into())
        })
    }

    /// Run independent traversal batches for multiple (query, context, candidates)
    /// groups concurrently with bounded concurrency, preserving group order.
    pub async fn decide_traversal_groups(
        &self,
        groups: Vec<(String, String, Vec<NodeSummary>, usize)>,
    ) -> Vec<Result<Vec<TraversalDecision>>> {
        let concurrency = self.config().concurrency;
        let this = self.clone();
        map_with_concurrency(groups, concurrency, move |(query, ctx, cands, max_sel)| {
            let this = this.clone();
            async move { this.decide_traversal(&query, &ctx, &cands, max_sel).await }
        })
        .await
    }
}

/// Snapshot of shared counters used to compute per-request deltas.
#[derive(Debug, Clone, Default)]
pub struct DecisionsBaseline {
    pub usage: LlmUsageAggregate,
    pub cache: DecisionCacheStats,
    pub path_hits: u64,
    pub path_misses: u64,
}

impl DecisionsService {
    /// Capture cumulative counters before a REASON request.
    pub fn baseline(&self) -> DecisionsBaseline {
        let (path_hits, path_misses) = self
            .path_cache()
            .map(|p| (p.hits(), p.misses()))
            .unwrap_or((0, 0));
        DecisionsBaseline {
            usage: self.client.usage_tracker().snapshot(),
            cache: self.client.cache_stats(),
            path_hits,
            path_misses,
        }
    }

    /// Delta of usage / cache counters since `baseline` (safe under concurrency
    /// only when a single request is in flight; concurrent requests still get
    /// approximate deltas from the shared trackers).
    pub fn delta_since(&self, baseline: &DecisionsBaseline) -> DecisionsBaseline {
        let after = self.baseline();
        let usage_delta = usage_delta(&baseline.usage, &after.usage);
        DecisionsBaseline {
            usage: usage_delta,
            cache: DecisionCacheStats {
                hits: after.cache.hits.saturating_sub(baseline.cache.hits),
                misses: after.cache.misses.saturating_sub(baseline.cache.misses),
            },
            path_hits: after.path_hits.saturating_sub(baseline.path_hits),
            path_misses: after.path_misses.saturating_sub(baseline.path_misses),
        }
    }
}

fn usage_delta(before: &LlmUsageAggregate, after: &LlmUsageAggregate) -> LlmUsageAggregate {
    let start = before.records.len().min(after.records.len());
    let records: Vec<_> = after.records[start..].to_vec();
    let mut agg = LlmUsageAggregate::default();
    for rec in records {
        agg.record(rec);
    }
    // Prefer record-derived totals; fall back to counter subtraction if records
    // were truncated somehow.
    if agg.calls == 0 && after.calls > before.calls {
        agg.calls = after.calls.saturating_sub(before.calls);
        agg.input_tokens = after.input_tokens.saturating_sub(before.input_tokens);
        agg.output_tokens = after.output_tokens.saturating_sub(before.output_tokens);
        if let (Some(a), Some(b)) = (after.estimated_cost_usd, before.estimated_cost_usd) {
            agg.estimated_cost_usd = Some((a - b).max(0.0));
        } else {
            agg.estimated_cost_usd = after.estimated_cost_usd;
        }
    }
    agg
}

/// Process-wide shared service; `None` means use the LLM path.
///
/// Built once on first call so decision/path caches live across REASON requests.
pub fn try_service_from_env() -> Option<Arc<DecisionsService>> {
    SHARED_DECISIONS
        .get_or_init(|| DecisionsService::from_env().map(Arc::new))
        .clone()
}

/// Invalidate the shared path cache (call on document ingest / update / delete).
pub fn invalidate_shared_path_cache() {
    if let Some(Some(svc)) = SHARED_DECISIONS.get() {
        if let Some(pc) = svc.path_cache() {
            pc.invalidate();
        }
    }
}

/// Returns true when env asks for Decisions and credentials exist.
pub fn decisions_active() -> bool {
    let cfg = DecisionConfig::from_env();
    cfg.provider == DecisionProviderKind::Decisions && cfg.has_credentials()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruction_templates_are_stable() {
        assert!(TRAVERSAL_INSTRUCTION.contains("likely to contain"));
        assert!(SUFFICIENCY_INSTRUCTION.contains("enough information"));
        assert!(EXPAND_GATE_INSTRUCTION.contains("answer the query"));
    }

    #[test]
    fn usage_delta_uses_new_records_only() {
        let mut before = LlmUsageAggregate::default();
        before.record(crate::llm::LlmCallRecord {
            provider: "gateway".into(),
            model: "m".into(),
            kind: crate::llm::LlmCallKind::Decision,
            phase: "query".into(),
            usage: crate::llm::TokenUsage::new(10, 0),
            duration_secs: 0.1,
            estimated_cost_usd: Some(0.01),
        });
        let mut after = before.clone();
        after.record(crate::llm::LlmCallRecord {
            provider: "gateway".into(),
            model: "m".into(),
            kind: crate::llm::LlmCallKind::Decision,
            phase: "query".into(),
            usage: crate::llm::TokenUsage::new(5, 0),
            duration_secs: 0.05,
            estimated_cost_usd: Some(0.005),
        });
        let d = usage_delta(&before, &after);
        assert_eq!(d.calls, 1);
        assert_eq!(d.input_tokens, 5);
        assert!((d.estimated_cost_usd.unwrap() - 0.005).abs() < 1e-9);
    }
}
