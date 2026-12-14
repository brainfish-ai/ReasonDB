//! Query trace types for audit and observability
//!
//! Every REASON query produces a `QueryTrace` that captures the full
//! retrieval process across all pipeline phases, including query decomposition,
//! BM25 candidate selection, structural filtering, LLM ranking, and beam search.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

// ==================== Core Trace ====================

/// Complete audit record for a single REASON query execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryTrace {
    /// Unique identifier for this trace
    pub trace_id: String,
    /// The original user query
    pub query: String,
    /// Table ID this query was run against
    pub table_id: String,
    /// When the query was executed
    pub created_at: DateTime<Utc>,
    /// Total wall-clock duration in milliseconds
    pub duration_ms: u64,
    /// Phase 0 — query decomposition (if performed)
    pub decomposition: Option<DecompositionTrace>,
    /// BM25 candidate selection
    pub bm25_selection: Bm25SelectionTrace,
    /// Tree-grep structural filter
    pub structural_filter: StructuralFilterTrace,
    /// LLM summary ranking
    pub llm_ranking: LlmRankingTrace,
    /// Beam search deep reasoning
    pub beam_reasoning: BeamReasoningTrace,
    /// Final results returned to the caller
    pub final_results: Vec<FinalResultTrace>,
    /// Aggregated LLM token usage for this query (input + output across all calls)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_usage: Option<LlmUsageTrace>,
    /// Optional local cross-encoder rerank cascade stats
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rerank_cascade: Option<RerankCascadeTrace>,
    /// Evidence sufficiency / abstention outcome (after verify)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sufficiency: Option<SufficiencyTrace>,
    /// Whether expansion was triggered by weak BM25 evidence (vs hit-count)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expansion: Option<ExpansionTrace>,
    /// Wall-clock per-stage latency (milliseconds).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage_timings: Option<StageTimings>,
    /// Decisions API cache / call counters for this query.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decisions: Option<DecisionsTrace>,
}

/// Per-stage wall-clock timings in milliseconds (REASON pipeline).
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StageTimings {
    pub bm25_ms: u64,
    pub rerank_ms: u64,
    pub llm_traversal_ms: u64,
    pub decisions_ms: u64,
    pub expansion_ms: u64,
    pub answer_ms: u64,
    pub ranking_ms: u64,
    pub structural_ms: u64,
}

/// Observability for the Decisions decision provider on one query.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DecisionsTrace {
    pub provider: String,
    pub model: String,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub path_cache_hits: u64,
    pub path_cache_misses: u64,
    pub calls: u64,
    pub input_tokens: u64,
    pub estimated_cost_usd: Option<f64>,
    pub fallback_to_llm: bool,
}

/// Query-expansion decision and signals used for the weak-evidence gate.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExpansionTrace {
    /// Whether LLM expansion was attempted
    pub expanded: bool,
    /// Why expansion ran or was skipped
    pub reason: String,
    /// Top BM25 score from the original query
    pub top_bm25_score: f32,
    /// Fraction of original query terms covered in top candidates
    pub term_coverage: f32,
    /// Number of expansion / sub-queries produced
    pub expansion_query_count: usize,
}

/// Sufficiency check + optional retry / abstention outcome.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SufficiencyTrace {
    /// Whether the sufficiency gate ran
    pub checked: bool,
    /// Whether first-pass evidence was judged sufficient
    pub sufficient: bool,
    /// Best confidence among returned matches (before abstain)
    pub best_confidence: f32,
    /// Whether an expanded-query retry was performed
    pub retried: bool,
    /// Whether the query abstained (returned no answer)
    pub abstained: bool,
    /// Human-readable reason for the outcome
    pub reason: String,
}

/// Token / cost totals captured for a query.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LlmUsageTrace {
    pub calls: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
}

/// Local reranker cascade observability.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct RerankCascadeTrace {
    /// Whether the cascade was enabled for this query
    pub enabled: bool,
    /// Candidates scored by the local reranker
    pub candidates: usize,
    /// Candidates that still required LLM verify (below confidence threshold)
    pub escalated_to_llm: usize,
    /// `escalated_to_llm / candidates` (0 when no candidates)
    pub escalation_rate: f32,
    /// Top rerank score observed
    pub top_score: f32,
    /// Configurable confidence threshold used
    pub confidence_threshold: f32,
}

// ==================== Phase 0: Decomposition ====================

/// Trace data captured during query decomposition.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecompositionTrace {
    /// Domain context used (if any)
    pub domain_context: Option<DomainContextTrace>,
    /// Sub-queries generated by the LLM
    pub sub_queries: Vec<SubQueryTrace>,
}

/// The domain context that was provided to the decomposer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DomainContextTrace {
    /// Name of the table
    pub table_name: String,
    /// Table description
    pub description: Option<String>,
    /// Domain vocabulary hints from table metadata["domain_vocab"]
    pub vocab_hints: Vec<String>,
    /// Explicit domain framing hints from table metadata["domain_context"]
    #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
    pub context_hints: std::collections::HashMap<String, String>,
}

/// A single sub-query produced by the decomposer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubQueryTrace {
    /// The expanded search query text
    pub text: String,
    /// LLM's rationale for this sub-query
    pub rationale: String,
    /// Number of BM25 candidate documents this sub-query produced
    pub bm25_hits: usize,
}

// ==================== BM25 Selection ====================

/// Trace data from the BM25 candidate selection phase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bm25SelectionTrace {
    /// Total unique candidates after deduplication across all sub-queries
    pub total_candidates: usize,
    /// Top-level BM25 hits per document
    pub hits: Vec<Bm25HitTrace>,
}

/// A single document hit from BM25 search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bm25HitTrace {
    pub document_id: String,
    pub document_title: String,
    /// Best BM25 score across all matched nodes in this document
    pub score: f32,
    /// Number of nodes in this document that matched query terms
    pub matched_node_count: usize,
    /// Sub-query that produced this hit (index into decomposition.sub_queries)
    pub sub_query_index: usize,
}

// ==================== Structural Filter ====================

/// Trace data from the structural tree-grep filter phase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructuralFilterTrace {
    /// Search terms extracted from the query
    pub terms: Vec<String>,
    /// Count of documents remaining after filtering
    pub filtered_count: usize,
    /// Per-document structural scores
    pub scores: Vec<TreeGrepScoreTrace>,
}

/// Structural score assigned to a document by tree-grep.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TreeGrepScoreTrace {
    pub document_id: String,
    pub document_title: String,
    /// Combined BM25 + structural score
    pub combined_score: f32,
    /// Section titles that matched query terms structurally
    pub matched_sections: Vec<String>,
}

// ==================== LLM Ranking ====================

/// Trace data from the LLM summary ranking phase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmRankingTrace {
    /// Number of documents input to this phase
    pub input_count: usize,
    /// Number of documents selected after ranking
    pub selected_count: usize,
    /// Whether the LLM ranking step was skipped (too few candidates)
    pub skipped_llm: bool,
    /// LLM-assigned rankings
    pub rankings: Vec<DocumentRankingTrace>,
}

/// LLM relevance ranking for a single document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentRankingTrace {
    pub document_id: String,
    pub document_title: String,
    /// Relevance score (0.0–1.0) assigned by LLM
    pub relevance: f32,
    /// LLM's brief reasoning for the score
    pub reasoning: String,
}

// ==================== Beam Reasoning ====================

/// Trace data from the LLM beam-search deep reasoning phase.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BeamReasoningTrace {
    /// Number of documents processed
    pub documents_processed: usize,
    /// Total LLM calls across all documents
    pub total_llm_calls: usize,
    /// Per-document beam traversal data
    pub documents: Vec<BeamDocumentTrace>,
}

/// Beam-search traversal trace for a single document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BeamDocumentTrace {
    pub document_id: String,
    pub document_title: String,
    /// Total nodes visited during traversal
    pub nodes_visited: usize,
    /// Nodes pruned (not explored)
    pub nodes_pruned: usize,
    /// LLM calls made for this document
    pub llm_calls: usize,
    /// Leaf nodes that were verified as relevant
    pub relevant_leaves: Vec<LeafVerificationTrace>,
}

/// A leaf node verified by the LLM during beam search.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeafVerificationTrace {
    pub node_id: String,
    pub node_title: String,
    /// Whether the LLM judged this node as relevant
    pub is_relevant: bool,
    /// Confidence score (0.0–1.0)
    pub confidence: f32,
    /// Path from document root to this leaf
    pub path: Vec<String>,
    /// Reasoning steps taken to reach this leaf (LLM decisions at each branch)
    pub reasoning_steps: Vec<BeamReasoningStep>,
}

/// A single LLM navigation decision made during beam traversal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BeamReasoningStep {
    /// Title of the node at which the decision was made
    pub node_title: String,
    /// LLM reasoning for choosing this branch
    pub decision: String,
    /// Confidence at this step
    pub confidence: f32,
}

// ==================== Final Results ====================

/// One document chunk returned as a final query result.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FinalResultTrace {
    pub document_id: String,
    pub document_title: String,
    pub node_id: String,
    pub node_title: String,
    /// Final confidence score
    pub confidence: f32,
    /// Path from document root to this node
    pub path: Vec<String>,
}

// ==================== Summary (for listing) ====================

/// Compact summary of a QueryTrace used when listing traces.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryTraceSummary {
    pub trace_id: String,
    pub query: String,
    pub table_id: String,
    pub created_at: DateTime<Utc>,
    pub duration_ms: u64,
    /// Number of final results returned
    pub result_count: usize,
    /// Number of sub-queries generated (0 = no decomposition)
    pub sub_query_count: usize,
    /// Total LLM calls across all phases
    pub total_llm_calls: usize,
    /// Number of BM25 candidates in phase 1
    pub candidate_count: usize,
    /// Total input tokens across LLM calls (0 if not recorded)
    #[serde(default)]
    pub input_tokens: u64,
    /// Total output tokens across LLM calls (0 if not recorded)
    #[serde(default)]
    pub output_tokens: u64,
    /// Optional estimated USD cost
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
    /// Cascade escalation rate when reranker was used
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalation_rate: Option<f32>,
}

impl From<QueryTrace> for QueryTraceSummary {
    fn from(t: QueryTrace) -> Self {
        QueryTraceSummary::from(&t)
    }
}

impl From<&QueryTrace> for QueryTraceSummary {
    fn from(t: &QueryTrace) -> Self {
        Self {
            trace_id: t.trace_id.clone(),
            query: t.query.clone(),
            table_id: t.table_id.clone(),
            created_at: t.created_at,
            duration_ms: t.duration_ms,
            result_count: t.final_results.len(),
            sub_query_count: t
                .decomposition
                .as_ref()
                .map(|d| d.sub_queries.len())
                .unwrap_or(0),
            total_llm_calls: t.beam_reasoning.total_llm_calls + 1, // +1 for llm_ranking
            candidate_count: t.bm25_selection.total_candidates,
            input_tokens: t.llm_usage.as_ref().map(|u| u.input_tokens).unwrap_or(0),
            output_tokens: t.llm_usage.as_ref().map(|u| u.output_tokens).unwrap_or(0),
            estimated_cost_usd: t.llm_usage.as_ref().and_then(|u| u.estimated_cost_usd),
            escalation_rate: t.rerank_cascade.as_ref().map(|c| c.escalation_rate),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_trace(
        trace_id: &str,
        table_id: &str,
        sub_query_count: usize,
        beam_llm_calls: usize,
        candidates: usize,
        results: usize,
    ) -> QueryTrace {
        QueryTrace {
            trace_id: trace_id.to_string(),
            query: "test query".to_string(),
            table_id: table_id.to_string(),
            created_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
            duration_ms: 42,
            decomposition: if sub_query_count > 0 {
                Some(DecompositionTrace {
                    domain_context: None,
                    sub_queries: (0..sub_query_count)
                        .map(|i| SubQueryTrace {
                            text: format!("sub query {i}"),
                            rationale: "rationale".to_string(),
                            bm25_hits: 3,
                        })
                        .collect(),
                })
            } else {
                None
            },
            bm25_selection: Bm25SelectionTrace {
                total_candidates: candidates,
                hits: vec![],
            },
            structural_filter: StructuralFilterTrace {
                terms: vec![],
                filtered_count: 0,
                scores: vec![],
            },
            llm_ranking: LlmRankingTrace {
                input_count: 0,
                selected_count: 0,
                skipped_llm: false,
                rankings: vec![],
            },
            beam_reasoning: BeamReasoningTrace {
                documents_processed: 0,
                total_llm_calls: beam_llm_calls,
                documents: vec![],
            },
            final_results: (0..results)
                .map(|i| FinalResultTrace {
                    document_id: format!("doc_{i}"),
                    document_title: format!("Doc {i}"),
                    node_id: format!("node_{i}"),
                    node_title: format!("Node {i}"),
                    confidence: 0.9,
                    path: vec![],
                })
                .collect(),
            llm_usage: None,
            rerank_cascade: None,
            sufficiency: None,
            expansion: None,
            stage_timings: None,
            decisions: None,
        }
    }

    #[test]
    fn test_query_trace_summary_from() {
        let trace = make_trace("tr-1", "tbl-1", 3, 5, 10, 2);
        let summary = QueryTraceSummary::from(&trace);

        assert_eq!(summary.trace_id, "tr-1");
        assert_eq!(summary.table_id, "tbl-1");
        assert_eq!(summary.result_count, 2);
        assert_eq!(summary.sub_query_count, 3);
        assert_eq!(summary.candidate_count, 10);
        // beam_reasoning.total_llm_calls (5) + 1 for llm_ranking phase
        assert_eq!(summary.total_llm_calls, 6);
        assert_eq!(summary.duration_ms, 42);
    }

    #[test]
    fn test_summary_no_decomposition() {
        let trace = make_trace("tr-2", "tbl-1", 0, 0, 0, 0);
        let summary = QueryTraceSummary::from(&trace);
        assert_eq!(summary.sub_query_count, 0);
    }

    #[test]
    fn test_query_trace_serialization_round_trip() {
        let trace = make_trace("tr-3", "tbl-2", 2, 4, 8, 3);
        let json = serde_json::to_string(&trace).expect("serialization failed");
        let restored: QueryTrace = serde_json::from_str(&json).expect("deserialization failed");

        assert_eq!(restored.trace_id, trace.trace_id);
        assert_eq!(restored.query, trace.query);
        assert_eq!(restored.duration_ms, trace.duration_ms);
        assert_eq!(restored.bm25_selection.total_candidates, 8);
        assert_eq!(restored.beam_reasoning.total_llm_calls, 4);
        assert_eq!(restored.final_results.len(), 3);
        assert_eq!(
            restored.decomposition.as_ref().map(|d| d.sub_queries.len()),
            Some(2)
        );
    }

    #[test]
    fn test_beam_reasoning_step_fields() {
        let step = BeamReasoningStep {
            node_title: "Section 3".to_string(),
            decision: "relevant to query".to_string(),
            confidence: 0.85,
        };
        assert_eq!(step.node_title, "Section 3");
        assert!((step.confidence - 0.85).abs() < f32::EPSILON);
    }
}
