//! LLM-powered semantic search execution
//!
//! This module handles REASON clause execution using an agentic search pattern:
//! 1. BM25 pre-filter (if SEARCH clause) or table filter → get candidates
//! 2. Recursive tree-grep pre-filter → structural re-ranking (zero LLM calls)
//! 3. LLM scans document summaries → ranks top N most relevant
//! 4. LLM deep reasoning → only on top N documents (parallel execution)

use std::collections::HashMap;
use std::sync::Arc;

use chrono::Utc;
use futures::future::join_all;
use tokio::sync::mpsc;

use crate::decisions::try_service_from_env;
use crate::engine::{SearchConfig, SearchEngine};
use crate::error::Result;
use crate::llm::{DocumentSummary, ReasoningEngine};
use crate::model::Document;
use crate::query_decomposer::{DomainContext, SubQuery};
use crate::reason_config::{
    clearly_sufficient, evidence_is_weak, merge_weighted_terms, query_term_coverage,
    ReasonRetrievalConfig, WeightedTerm,
};
use crate::rql::ast::Query;
use crate::store::NodeStore;
use crate::text_index::TextIndex;
use crate::trace::{
    BeamDocumentTrace, BeamReasoningStep, BeamReasoningTrace, Bm25SelectionTrace, DecisionsTrace,
    DecompositionTrace, DomainContextTrace, ExpansionTrace, FinalResultTrace,
    LeafVerificationTrace, LlmRankingTrace, LlmUsageTrace, QueryTrace, RerankCascadeTrace,
    StageTimings, StructuralFilterTrace, SubQueryTrace, SufficiencyTrace, TreeGrepScoreTrace,
};
use crate::tree_grep;

use super::types::{
    DocumentMatch, MatchedNode, QueryResult, QueryStats, ReasonPhase, ReasonPhaseStatus,
    ReasonProgress,
};

/// Configuration constants
const MAX_CANDIDATES: usize = 100;
const SAFE_TABLE_SIZE: usize = 1000;
const MAX_CONCURRENT: usize = 5;

#[derive(Debug, Default, Clone)]
struct CascadeStats {
    candidates: usize,
    escalated: usize,
    top_score: f32,
    /// Summed LLM decide_next_step wall time across docs (ms).
    traversal_decision_ms: u64,
    /// Summed LLM verify wall time across docs (ms).
    verify_ms: u64,
}

fn reasoner_usage_snapshot<R: ReasoningEngine + ?Sized>(reasoner: &R) -> Option<LlmUsageTrace> {
    reasoner.usage_snapshot().map(|agg| LlmUsageTrace {
        calls: agg.calls,
        input_tokens: agg.input_tokens,
        output_tokens: agg.output_tokens,
        estimated_cost_usd: agg.estimated_cost_usd,
    })
}

// ==================== Candidate Document ====================

/// A BM25 node-level hit preserved through the pipeline.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct NodeHit {
    pub node_id: String,
    pub title: String,
    pub score: f32,
    pub snippet: Option<String>,
    /// Which query produced this hit: 0 = original, 1+ = sub-query index.
    pub sub_query_idx: usize,
}

/// A candidate document with BM25 node-level hit info and tree-grep signals.
#[derive(Debug, Clone)]
pub struct CandidateDocument {
    pub document: Document,
    pub bm25_score: f32,
    pub matched_nodes: Vec<NodeHit>,
    pub matched_sections: Vec<String>,
    pub best_snippet: Option<String>,
}

// ==================== Progress Helper ====================

/// Send a progress event, ignoring channel errors (receiver may have dropped).
async fn send_progress(tx: &Option<mpsc::Sender<ReasonProgress>>, event: ReasonProgress) {
    if let Some(tx) = tx {
        let _ = tx.send(event).await;
    }
}

// ==================== Public API ====================

/// Execute a REASON (semantic search) query using the LLM.
pub async fn execute_reason_query<R: ReasoningEngine + Send + Sync + 'static>(
    store: &Arc<NodeStore>,
    query: &Query,
    reason_query: &str,
    min_confidence: Option<f32>,
    text_index: Option<&TextIndex>,
    reasoner: Arc<R>,
) -> Result<QueryResult> {
    execute_reason_query_with_progress(
        store,
        query,
        reason_query,
        min_confidence,
        text_index,
        reasoner,
        None,
    )
    .await
}

/// Execute a REASON query with optional progress reporting via an mpsc channel.
///
/// When `progress_tx` is `Some`, progress events are emitted at each phase boundary
/// so callers (e.g. SSE endpoints) can stream them to clients.
///
/// A `QueryTrace` is assembled across all phases and persisted to the store at the end.
/// The `trace_id` is included in the returned `QueryResult`.
pub async fn execute_reason_query_with_progress<R: ReasoningEngine + Send + Sync + 'static>(
    store: &Arc<NodeStore>,
    query: &Query,
    reason_query: &str,
    min_confidence: Option<f32>,
    text_index: Option<&TextIndex>,
    reasoner: Arc<R>,
    progress_tx: Option<mpsc::Sender<ReasonProgress>>,
) -> Result<QueryResult> {
    let start = std::time::Instant::now();

    // Resolve table name to ID
    let table_id = store.resolve_table_id(&query.from.table)?;

    // Generate a unique trace ID for this query
    let trace_id = format!("trc_{}", uuid_short());

    reasoner.usage_reset();
    reasoner.usage_set_phase("query");

    // LIMIT controls how many results to return; reason over more to find the best ones
    let result_limit = query.limit.as_ref().map(|l| l.count).unwrap_or(10);
    let target_docs = (result_limit * 2).clamp(6, 20);

    let config = SearchConfig {
        min_confidence: min_confidence.unwrap_or(0.3),
        max_results: result_limit,
        rerank_cascade: std::env::var("REASONDB_RERANK_CASCADE")
            .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
            .unwrap_or(false),
        rerank_confidence_threshold: crate::rerank::configured_rerank_threshold(),
        ..Default::default()
    };

    let retrieval_cfg = ReasonRetrievalConfig::from_env();
    let decisions = try_service_from_env();
    // Snapshot shared counters so per-request traces report deltas, not
    // process-lifetime totals (service is process-wide via OnceLock).
    let decisions_baseline = decisions.as_ref().map(|svc| svc.baseline());
    let mut stage_timings = StageTimings::default();
    let mut decisions_fallback = false;

    // Create search engine for deep reasoning (optional Decisions traversal).
    let engine = SearchEngine::with_config(store.clone(), reasoner.clone(), config)
        .with_decisions(decisions.clone());

    // Path-cache corpus fingerprint (invalidates on re-ingest / version change).
    if let Some(svc) = decisions.as_ref() {
        if svc.config().path_cache_enabled {
            if let Ok(docs) = store.list_documents() {
                let fps: Vec<(String, String)> = docs
                    .iter()
                    .filter(|d| d.table_id == table_id)
                    .map(|d| {
                        let ver = d
                            .version
                            .clone()
                            .unwrap_or_else(|| d.updated_at.timestamp_millis().to_string());
                        (d.id.clone(), ver)
                    })
                    .collect();
                svc.bump_corpus(&table_id, &fps);
            }
        }
    }

    // ---------------------------------------------------------------
    // PHASE 0: Query Decomposition (weak-evidence gate)
    //
    // Step 0a: Run BM25 with the original query first (fast, no LLM).
    // Expansion is skipped only when evidence looks *strong* (high top
    // BM25 score AND good query-term coverage) — NOT merely because
    // OR-matching returned ≥3 document hits (the old case-#5 bug).
    //
    // Step 0b: When evidence is weak, ask the LLM for domain paraphrases.
    // A 15-second timeout bounds cold-path latency.
    // ---------------------------------------------------------------

    let table = store.get_table(&table_id).ok().flatten();
    let domain_context: Option<DomainContext> = table.as_ref().map(|t| {
        let vocab_hints = t
            .metadata
            .get("domain_vocab")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let context_hints = t
            .metadata
            .get("domain_context")
            .and_then(|v| v.as_object())
            .map(|obj| {
                obj.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default();

        DomainContext {
            table_name: t.name.clone(),
            description: t.description.clone(),
            vocab_hints,
            context_hints,
        }
    });

    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Candidates,
            status: ReasonPhaseStatus::Started,
            message: "Decomposing query...".to_string(),
            detail: Some(serde_json::json!({ "trace_id": trace_id })),
        },
    )
    .await;

    // Step 0a: BM25 pre-filter — run original query before calling the LLM.
    let bm25_start = std::time::Instant::now();
    let orig_candidates =
        get_candidates(store, query, reason_query, text_index, &table_id).unwrap_or_default();
    stage_timings.bm25_ms = bm25_start.elapsed().as_millis() as u64;
    let orig_candidate_count = orig_candidates.len();
    let top_bm25_score = orig_candidates
        .iter()
        .map(|c| c.bm25_score)
        .fold(0.0_f32, f32::max);
    let coverage_text = build_coverage_text(&orig_candidates, retrieval_cfg.expand_coverage_top_k);
    let term_coverage = query_term_coverage(reason_query, &coverage_text);
    let weak = evidence_is_weak(top_bm25_score, term_coverage, &retrieval_cfg);

    // Optional Decisions expand-gate: ask whether passages already answer the
    // query. High probability → skip expansion even if BM25 looked weak.
    let expand_gate_cfg = decisions
        .as_ref()
        .map(|d| d.config().expand_gate)
        .unwrap_or(false);
    let mut should_expand = retrieval_cfg.query_expand && weak;
    let mut expand_gate_reason: Option<String> = None;

    // Speculative LLM rewrite started alongside the expand-gate (when enabled).
    let mut speculative_sqs: Option<Vec<SubQuery>> = None;

    if should_expand && expand_gate_cfg {
        if let Some(svc) = decisions.as_ref() {
            let gate_start = std::time::Instant::now();
            let speculative = svc.config().speculative_expansion;
            let passages = coverage_text.clone();

            if speculative {
                let (gate_result, decomp_result) = tokio::join!(
                    tokio::time::timeout(
                        std::time::Duration::from_millis(svc.config().timeout_ms),
                        svc.expand_gate(reason_query, &passages),
                    ),
                    tokio::time::timeout(
                        std::time::Duration::from_secs(15),
                        reasoner.decompose_query(reason_query, domain_context.as_ref()),
                    ),
                );
                stage_timings.decisions_ms = stage_timings
                    .decisions_ms
                    .saturating_add(gate_start.elapsed().as_millis() as u64);
                match gate_result {
                    Ok(Ok(p)) if p >= svc.config().expand_gate_threshold => {
                        should_expand = false;
                        expand_gate_reason = Some(format!(
                            "decisions expand-gate skipped expansion (p={p:.2} >= {:.2})",
                            svc.config().expand_gate_threshold
                        ));
                    }
                    Ok(Ok(p)) => {
                        expand_gate_reason = Some(format!(
                            "decisions expand-gate triggered expansion (p={p:.2} < {:.2})",
                            svc.config().expand_gate_threshold
                        ));
                        if let Ok(Ok(sqs)) = decomp_result {
                            speculative_sqs = Some(sqs);
                        }
                    }
                    Ok(Err(e)) => {
                        decisions_fallback = true;
                        tracing::warn!(error = %e, "Decisions expand-gate failed — using BM25 heuristic");
                        if let Ok(Ok(sqs)) = decomp_result {
                            speculative_sqs = Some(sqs);
                        }
                    }
                    Err(_) => {
                        decisions_fallback = true;
                        tracing::warn!("Decisions expand-gate timed out — using BM25 heuristic");
                        if let Ok(Ok(sqs)) = decomp_result {
                            speculative_sqs = Some(sqs);
                        }
                    }
                }
            } else {
                let gate_result = tokio::time::timeout(
                    std::time::Duration::from_millis(svc.config().timeout_ms),
                    svc.expand_gate(reason_query, &passages),
                )
                .await;
                stage_timings.decisions_ms = stage_timings
                    .decisions_ms
                    .saturating_add(gate_start.elapsed().as_millis() as u64);
                match gate_result {
                    Ok(Ok(p)) if p >= svc.config().expand_gate_threshold => {
                        should_expand = false;
                        expand_gate_reason = Some(format!(
                            "decisions expand-gate skipped expansion (p={p:.2} >= {:.2})",
                            svc.config().expand_gate_threshold
                        ));
                    }
                    Ok(Ok(p)) => {
                        expand_gate_reason = Some(format!(
                            "decisions expand-gate triggered expansion (p={p:.2} < {:.2})",
                            svc.config().expand_gate_threshold
                        ));
                    }
                    Ok(Err(e)) => {
                        decisions_fallback = true;
                        tracing::warn!(error = %e, "Decisions expand-gate failed — using BM25 heuristic");
                    }
                    Err(_) => {
                        decisions_fallback = true;
                        tracing::warn!("Decisions expand-gate timed out — using BM25 heuristic");
                    }
                }
            }
        }
    }

    let expansion_start = std::time::Instant::now();
    let (mut sub_queries, expansion_trace) = if !retrieval_cfg.query_expand {
        (
            Vec::new(),
            ExpansionTrace {
                expanded: false,
                reason: "query expansion disabled by config".into(),
                top_bm25_score,
                term_coverage,
                expansion_query_count: 0,
            },
        )
    } else if !should_expand {
        tracing::info!(
            orig_candidate_count,
            top_bm25_score,
            term_coverage,
            reason_query = %reason_query,
            "REASON Phase 0: skipped LLM decomposition (strong evidence or expand-gate)"
        );
        (
            Vec::new(),
            ExpansionTrace {
                expanded: false,
                reason: expand_gate_reason.unwrap_or_else(|| {
                    format!(
                        "strong evidence (top_bm25={top_bm25_score:.2}, coverage={term_coverage:.2})"
                    )
                }),
                top_bm25_score,
                term_coverage,
                expansion_query_count: 0,
            },
        )
    } else if let Some(sqs) = speculative_sqs {
        let count = sqs.len();
        let reason = expand_gate_reason.unwrap_or_else(|| {
            format!("weak evidence (top_bm25={top_bm25_score:.2}, coverage={term_coverage:.2})")
        });
        (
            sqs,
            ExpansionTrace {
                expanded: count > 0,
                reason: format!("{reason} [speculative rewrite]"),
                top_bm25_score,
                term_coverage,
                expansion_query_count: count,
            },
        )
    } else {
        tracing::info!(
            orig_candidate_count,
            top_bm25_score,
            term_coverage,
            reason_query = %reason_query,
            "REASON Phase 0: weak evidence — running LLM expansion"
        );
        let decompose_result = tokio::time::timeout(
            std::time::Duration::from_secs(15),
            reasoner.decompose_query(reason_query, domain_context.as_ref()),
        )
        .await;

        let sqs = match decompose_result {
            Ok(Ok(sqs)) => sqs,
            Ok(Err(e)) => {
                tracing::warn!(
                    reason_query = %reason_query,
                    error = %e,
                    "REASON Phase 0: decomposition LLM error, using passthrough"
                );
                vec![]
            }
            Err(_elapsed) => {
                tracing::warn!(
                    reason_query = %reason_query,
                    "REASON Phase 0: decomposition timed out (>15s), using passthrough"
                );
                reasoner.mark_retrieval_unhealthy();
                vec![]
            }
        };
        let count = sqs.len();
        let reason = expand_gate_reason.unwrap_or_else(|| {
            format!("weak evidence (top_bm25={top_bm25_score:.2}, coverage={term_coverage:.2})")
        });
        (
            sqs,
            ExpansionTrace {
                expanded: count > 0,
                reason,
                top_bm25_score,
                term_coverage,
                expansion_query_count: count,
            },
        )
    };
    stage_timings.expansion_ms = expansion_start.elapsed().as_millis() as u64;

    tracing::info!(
        sub_query_count = sub_queries.len(),
        orig_candidate_count,
        top_bm25_score,
        term_coverage,
        reason_query = %reason_query,
        "REASON Phase 0 (decomposition): complete"
    );

    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Candidates,
            status: ReasonPhaseStatus::Started,
            message: "Fetching candidates...".to_string(),
            detail: Some(serde_json::json!({ "trace_id": trace_id })),
        },
    )
    .await;

    // ---------------------------------------------------------------
    // PHASE 1: BM25 Candidate Selection — original query + sub-queries
    //
    // The original-query candidates were already fetched in Phase 0a.
    // Here we add candidates from any sub-queries produced by the LLM
    // and union the sets.  For each document the best BM25 score from
    // any query is kept; node hits are merged and tagged with the
    // sub_query_idx that found them so Phase 4 can verify them with
    // the right query text.
    // ---------------------------------------------------------------
    let mut phase1_hit_traces: Vec<crate::trace::Bm25HitTrace> = Vec::new();
    let mut combined_candidates: HashMap<String, CandidateDocument> = HashMap::new();
    let mut bm25_hits_per_sub_query: Vec<usize> = vec![orig_candidate_count];

    // Add original-query candidates (sub_query_idx = 0)
    for c in orig_candidates {
        let doc_id = c.document.id.clone();
        phase1_hit_traces.push(crate::trace::Bm25HitTrace {
            document_id: doc_id.clone(),
            document_title: c.document.title.clone(),
            score: c.bm25_score,
            matched_node_count: c.matched_nodes.len(),
            sub_query_index: 0,
        });
        combined_candidates.entry(doc_id).or_insert(c);
    }

    // Add sub-query candidates (sub_query_idx = 1..N), with dampened BM25 weight.
    for (sq_idx, sq) in sub_queries.iter().enumerate() {
        let sq_query_idx = sq_idx + 1;
        let sq_candidates =
            get_candidates(store, query, &sq.text, text_index, &table_id).unwrap_or_default();
        bm25_hits_per_sub_query.push(sq_candidates.len());

        for mut c in sq_candidates {
            // Expansion / paraphrase hits are weighted lower than the original query.
            c.bm25_score *= retrieval_cfg.expand_bm25_weight;
            for hit in c.matched_nodes.iter_mut() {
                hit.sub_query_idx = sq_query_idx;
                hit.score *= retrieval_cfg.expand_bm25_weight;
            }

            let doc_id = c.document.id.clone();
            phase1_hit_traces.push(crate::trace::Bm25HitTrace {
                document_id: doc_id.clone(),
                document_title: c.document.title.clone(),
                score: c.bm25_score,
                matched_node_count: c.matched_nodes.len(),
                sub_query_index: sq_query_idx,
            });

            combined_candidates
                .entry(doc_id)
                .and_modify(|existing| {
                    // Keep the higher BM25 score across queries
                    if c.bm25_score > existing.bm25_score {
                        existing.bm25_score = c.bm25_score;
                    }
                    // Merge node hits: add new nodes, keep lower sub_query_idx for
                    // nodes found by multiple queries so they get verified with the
                    // original query text (most precise).
                    for node_hit in &c.matched_nodes {
                        if let Some(existing_hit) = existing
                            .matched_nodes
                            .iter_mut()
                            .find(|n| n.node_id == node_hit.node_id)
                        {
                            existing_hit.sub_query_idx =
                                existing_hit.sub_query_idx.min(node_hit.sub_query_idx);
                            existing_hit.score = existing_hit.score.max(node_hit.score);
                        } else {
                            existing.matched_nodes.push(node_hit.clone());
                        }
                    }
                })
                .or_insert(c);
        }
    }

    let mut candidates: Vec<CandidateDocument> = combined_candidates.into_values().collect();
    candidates.sort_by(|a, b| {
        b.bm25_score
            .partial_cmp(&a.bm25_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    candidates.truncate(MAX_CANDIDATES);

    let phase1_trace = Bm25SelectionTrace {
        total_candidates: candidates.len(),
        hits: phase1_hit_traces,
    };

    tracing::info!(
        candidate_count = candidates.len(),
        sub_query_count = sub_queries.len(),
        reason_query = %reason_query,
        "REASON Phase 1 (BM25): candidates retrieved (union of original + sub-queries)"
    );

    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Candidates,
            status: ReasonPhaseStatus::Completed,
            message: format!("Found {} candidates", candidates.len()),
            detail: Some(serde_json::json!({ "count": candidates.len(), "trace_id": trace_id })),
        },
    )
    .await;

    // ---------------------------------------------------------------
    // PHASE 2: Structural Filtering via recursive tree-grep
    // ---------------------------------------------------------------
    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Filtering,
            status: ReasonPhaseStatus::Started,
            message: "Analyzing document structure...".to_string(),
            detail: None,
        },
    )
    .await;

    let structural_start = std::time::Instant::now();
    // Original query terms (weight 1.0) + expansion synonyms (lower weight).
    let expansion_texts: Vec<String> = sub_queries.iter().map(|sq| sq.text.clone()).collect();
    let weighted_terms = merge_weighted_terms(
        reason_query,
        &expansion_texts,
        retrieval_cfg.expand_term_weight,
    );
    let terms: Vec<String> = weighted_terms.iter().map(|t| t.term.clone()).collect();

    let phase2_trace;
    if !weighted_terms.is_empty() {
        let (filtered, tree_grep_scores) =
            apply_tree_grep_filter_with_trace(store, candidates, &weighted_terms, target_docs);
        phase2_trace = StructuralFilterTrace {
            terms: terms.clone(),
            filtered_count: filtered.len(),
            scores: tree_grep_scores,
        };
        candidates = filtered;
    } else {
        phase2_trace = StructuralFilterTrace {
            terms: vec![],
            filtered_count: candidates.len(),
            scores: vec![],
        };
    }
    stage_timings.structural_ms = structural_start.elapsed().as_millis() as u64;

    tracing::info!(
        filtered_count = candidates.len(),
        terms = ?terms,
        expansion_terms = expansion_texts.len(),
        "REASON Phase 2 (tree-grep): structural filter applied"
    );

    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Filtering,
            status: ReasonPhaseStatus::Completed,
            message: format!("Structural analysis complete ({} terms)", terms.len()),
            detail: Some(serde_json::json!({ "terms": terms, "count": candidates.len() })),
        },
    )
    .await;

    // ---------------------------------------------------------------
    // PHASE 3: LLM Summary Ranking
    // ---------------------------------------------------------------
    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Ranking,
            status: ReasonPhaseStatus::Started,
            message: "Ranking documents by relevance...".to_string(),
            detail: None,
        },
    )
    .await;

    let phase3_input_count = candidates.len();
    let skip_threshold = target_docs + (target_docs / 2).max(2);
    let skipped_llm = phase3_input_count <= skip_threshold;

    let ranking_start = std::time::Instant::now();
    let (ranked_candidates, phase3_rankings) = rank_documents_by_summary_with_trace(
        store,
        candidates,
        reason_query,
        target_docs,
        &reasoner,
    )
    .await;
    stage_timings.ranking_ms = ranking_start.elapsed().as_millis() as u64;

    let phase3_trace = LlmRankingTrace {
        input_count: phase3_input_count,
        selected_count: ranked_candidates.len(),
        skipped_llm,
        rankings: phase3_rankings,
    };

    tracing::info!(
        ranked_count = ranked_candidates.len(),
        "REASON Phase 3 (LLM ranking): documents ranked"
    );

    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Ranking,
            status: ReasonPhaseStatus::Completed,
            message: format!("Selected top {} documents", ranked_candidates.len()),
            detail: Some(serde_json::json!({ "count": ranked_candidates.len() })),
        },
    )
    .await;

    // ---------------------------------------------------------------
    // PHASE 4: Deep LLM reasoning (parallel)
    // ---------------------------------------------------------------
    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Reasoning,
            status: ReasonPhaseStatus::Started,
            message: format!("Deep reasoning on {} documents...", ranked_candidates.len()),
            detail: Some(serde_json::json!({ "total": ranked_candidates.len() })),
        },
    )
    .await;

    // ---------------------------------------------------------------
    // PHASE 4: Deep LLM reasoning — passes sub-queries so Phase 4 can
    // verify sub-query BM25 hits with the vocabulary-matched query text.
    // ---------------------------------------------------------------
    let (mut all_matches, mut total_llm_calls, mut docs_processed, beam_doc_traces, cascade_stats) =
        execute_parallel_reasoning_with_trace(
            &engine,
            ranked_candidates,
            reason_query,
            &sub_queries,
            min_confidence,
            query,
            &progress_tx,
        )
        .await;
    // Attribute stage timings from instrumented decide vs verify counters —
    // not the full phase-4 wall clock (that previously mislabelled answer_ms).
    stage_timings.llm_traversal_ms = cascade_stats.traversal_decision_ms;
    stage_timings.answer_ms = cascade_stats.verify_ms;
    if let (Some(svc), Some(baseline)) = (decisions.as_ref(), decisions_baseline.as_ref()) {
        let delta = svc.delta_since(baseline);
        let decisions_call_ms: u64 = delta
            .usage
            .records
            .iter()
            .filter(|r| r.kind == crate::llm::LlmCallKind::Decision)
            .map(|r| (r.duration_secs * 1000.0) as u64)
            .sum();
        // Prefer summed call durations when available (accounts for concurrency).
        if decisions_call_ms > stage_timings.decisions_ms {
            stage_timings.decisions_ms = decisions_call_ms;
        }
    }

    let mut phase4_trace = BeamReasoningTrace {
        documents_processed: docs_processed,
        total_llm_calls,
        documents: beam_doc_traces,
    };

    let mut expansion_trace = expansion_trace;
    let mut sufficiency_trace = SufficiencyTrace {
        checked: false,
        sufficient: true,
        best_confidence: 0.0,
        retried: false,
        abstained: false,
        reason: String::new(),
    };

    // Sufficiency gate: Decisions predicate when configured, else verifier confidence.
    if retrieval_cfg.sufficiency_check {
        let best_confidence = all_matches
            .iter()
            .map(|m| m.confidence.unwrap_or(0.0))
            .fold(0.0_f32, f32::max);
        let mut sufficient =
            !all_matches.is_empty() && clearly_sufficient(best_confidence, None, &retrieval_cfg);

        let decisions_sufficiency = decisions.as_ref().is_some_and(|d| d.config().sufficiency);
        if decisions_sufficiency && !sufficient {
            if let Some(svc) = decisions.as_ref() {
                let passages: String = all_matches
                    .iter()
                    .flat_map(|m| m.matched_nodes.iter().map(|n| n.content.as_str()))
                    .take(8)
                    .collect::<Vec<_>>()
                    .join("\n---\n");
                let t0 = std::time::Instant::now();
                match tokio::time::timeout(
                    std::time::Duration::from_millis(svc.config().timeout_ms),
                    svc.check_sufficiency(reason_query, &passages),
                )
                .await
                {
                    Ok(Ok(p)) => {
                        sufficient = p >= svc.config().sufficiency_threshold;
                        sufficiency_trace.reason = format!(
                            "decisions sufficiency p={p:.2} (threshold={:.2})",
                            svc.config().sufficiency_threshold
                        );
                    }
                    Ok(Err(e)) => {
                        decisions_fallback = true;
                        tracing::warn!(error = %e, "Decisions sufficiency failed — using confidence heuristic");
                    }
                    Err(_) => {
                        decisions_fallback = true;
                        tracing::warn!(
                            "Decisions sufficiency timed out — using confidence heuristic"
                        );
                    }
                }
                stage_timings.decisions_ms = stage_timings
                    .decisions_ms
                    .saturating_add(t0.elapsed().as_millis() as u64);
            }
        }

        sufficiency_trace.checked = true;
        sufficiency_trace.best_confidence = best_confidence;
        sufficiency_trace.sufficient = sufficient;

        if !sufficient
            && retrieval_cfg.sufficiency_retry
            && retrieval_cfg.query_expand
            && !expansion_trace.expanded
        {
            tracing::info!(
                best_confidence,
                reason_query = %reason_query,
                "REASON sufficiency: insufficient evidence — one expanded-query retry"
            );
            sufficiency_trace.retried = true;

            let retry_sqs = match tokio::time::timeout(
                std::time::Duration::from_secs(15),
                reasoner.decompose_query(reason_query, domain_context.as_ref()),
            )
            .await
            {
                Ok(Ok(sqs)) => sqs,
                _ => Vec::new(),
            };

            if !retry_sqs.is_empty() {
                expansion_trace.expanded = true;
                expansion_trace.expansion_query_count = retry_sqs.len();
                expansion_trace.reason =
                    "sufficiency retry forced expansion after weak first-pass evidence".into();

                // Merge expansion BM25 hits into the existing candidate pool.
                let mut retry_candidates: HashMap<String, CandidateDocument> = HashMap::new();
                for m in &all_matches {
                    retry_candidates.insert(
                        m.document.id.clone(),
                        CandidateDocument {
                            document: m.document.clone(),
                            bm25_score: m.score.unwrap_or(0.0),
                            matched_nodes: Vec::new(),
                            matched_sections: Vec::new(),
                            best_snippet: None,
                        },
                    );
                }
                for (sq_idx, sq) in retry_sqs.iter().enumerate() {
                    let sq_query_idx = sq_idx + 1;
                    let sq_candidates =
                        get_candidates(store, query, &sq.text, text_index, &table_id)
                            .unwrap_or_default();
                    bm25_hits_per_sub_query.push(sq_candidates.len());
                    for mut c in sq_candidates {
                        c.bm25_score *= retrieval_cfg.expand_bm25_weight;
                        for hit in c.matched_nodes.iter_mut() {
                            hit.sub_query_idx = sq_query_idx;
                            hit.score *= retrieval_cfg.expand_bm25_weight;
                        }
                        retry_candidates
                            .entry(c.document.id.clone())
                            .and_modify(|existing| {
                                if c.bm25_score > existing.bm25_score {
                                    existing.bm25_score = c.bm25_score;
                                }
                                existing
                                    .matched_nodes
                                    .extend(c.matched_nodes.iter().cloned());
                            })
                            .or_insert(c);
                    }
                }
                sub_queries = retry_sqs;

                let mut retry_list: Vec<CandidateDocument> =
                    retry_candidates.into_values().collect();
                retry_list.sort_by(|a, b| {
                    b.bm25_score
                        .partial_cmp(&a.bm25_score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let expansion_texts: Vec<String> =
                    sub_queries.iter().map(|sq| sq.text.clone()).collect();
                let weighted = merge_weighted_terms(
                    reason_query,
                    &expansion_texts,
                    retrieval_cfg.expand_term_weight,
                );
                let (filtered, _) =
                    apply_tree_grep_filter_with_trace(store, retry_list, &weighted, target_docs);
                let (ranked, _) = rank_documents_by_summary_with_trace(
                    store,
                    filtered,
                    reason_query,
                    target_docs,
                    &reasoner,
                )
                .await;

                let (retry_matches, retry_calls, retry_docs, retry_beams, retry_cascade) =
                    execute_parallel_reasoning_with_trace(
                        &engine,
                        ranked,
                        reason_query,
                        &sub_queries,
                        min_confidence,
                        query,
                        &progress_tx,
                    )
                    .await;

                total_llm_calls += retry_calls;
                docs_processed = docs_processed.max(retry_docs);
                all_matches = retry_matches;
                phase4_trace = BeamReasoningTrace {
                    documents_processed: docs_processed,
                    total_llm_calls,
                    documents: retry_beams,
                };
                let _ = retry_cascade;

                let best_after = all_matches
                    .iter()
                    .map(|m| m.confidence.unwrap_or(0.0))
                    .fold(0.0_f32, f32::max);
                sufficiency_trace.best_confidence = best_after;
                sufficiency_trace.sufficient =
                    !all_matches.is_empty() && clearly_sufficient(best_after, None, &retrieval_cfg);
            }
        }

        if sufficiency_trace.sufficient {
            sufficiency_trace.reason = format!(
                "sufficient evidence (best_confidence={:.2})",
                sufficiency_trace.best_confidence
            );
        } else {
            sufficiency_trace.abstained = true;
            sufficiency_trace.reason = format!(
                "insufficient evidence after verify (best_confidence={:.2}); abstaining",
                sufficiency_trace.best_confidence
            );
            tracing::info!(
                best_confidence = sufficiency_trace.best_confidence,
                retried = sufficiency_trace.retried,
                "REASON sufficiency: abstaining"
            );
            all_matches.clear();
        }
    }

    let rerank_cascade = if engine.config().rerank_cascade || cascade_stats.candidates > 0 {
        let escalation_rate = if cascade_stats.candidates == 0 {
            0.0
        } else {
            cascade_stats.escalated as f32 / cascade_stats.candidates as f32
        };
        Some(RerankCascadeTrace {
            enabled: engine.config().rerank_cascade,
            candidates: cascade_stats.candidates,
            escalated_to_llm: cascade_stats.escalated,
            escalation_rate,
            top_score: cascade_stats.top_score,
            confidence_threshold: engine.config().rerank_confidence_threshold,
        })
    } else {
        None
    };

    let mut llm_usage = reasoner_usage_snapshot(reasoner.as_ref());
    // Fold per-request Decisions usage deltas into the query token/cost totals.
    if let (Some(svc), Some(baseline)) = (decisions.as_ref(), decisions_baseline.as_ref()) {
        let dsnap = svc.delta_since(baseline).usage;
        if dsnap.calls > 0 {
            match llm_usage.as_mut() {
                Some(u) => {
                    u.calls = u.calls.saturating_add(dsnap.calls);
                    u.input_tokens = u.input_tokens.saturating_add(dsnap.input_tokens);
                    u.output_tokens = u.output_tokens.saturating_add(dsnap.output_tokens);
                    if let Some(c) = dsnap.estimated_cost_usd {
                        u.estimated_cost_usd = Some(u.estimated_cost_usd.unwrap_or(0.0) + c);
                    }
                }
                None => {
                    llm_usage = Some(LlmUsageTrace {
                        calls: dsnap.calls,
                        input_tokens: dsnap.input_tokens,
                        output_tokens: dsnap.output_tokens,
                        estimated_cost_usd: dsnap.estimated_cost_usd,
                    });
                }
            }
        }
    }

    let decisions_trace =
        decisions
            .as_ref()
            .zip(decisions_baseline.as_ref())
            .map(|(svc, baseline)| {
                let delta = svc.delta_since(baseline);
                DecisionsTrace {
                    provider: "decisions".into(),
                    model: svc.config().model.clone(),
                    cache_hits: delta.cache.hits,
                    cache_misses: delta.cache.misses,
                    path_cache_hits: delta.path_hits,
                    path_cache_misses: delta.path_misses,
                    calls: delta.usage.calls,
                    input_tokens: delta.usage.input_tokens,
                    estimated_cost_usd: delta.usage.estimated_cost_usd,
                    fallback_to_llm: decisions_fallback,
                }
            });

    send_progress(
        &progress_tx,
        ReasonProgress {
            phase: ReasonPhase::Reasoning,
            status: ReasonPhaseStatus::Completed,
            message: if sufficiency_trace.abstained {
                "Reasoning complete (abstained)".to_string()
            } else {
                "Reasoning complete".to_string()
            },
            detail: Some(serde_json::json!({
                "matches": all_matches.len(),
                "abstained": sufficiency_trace.abstained,
            })),
        },
    )
    .await;

    // Sort by confidence
    let mut sorted_matches = all_matches;
    sorted_matches.sort_by(|a, b| {
        b.confidence
            .unwrap_or(0.0)
            .partial_cmp(&a.confidence.unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Build final result traces
    let final_results: Vec<FinalResultTrace> = sorted_matches
        .iter()
        .flat_map(|m| {
            m.matched_nodes.iter().map(|n| FinalResultTrace {
                document_id: m.document.id.clone(),
                document_title: m.document.title.clone(),
                node_id: n.node_id.clone(),
                node_title: n.title.clone(),
                confidence: n.confidence,
                path: n.path.clone(),
            })
        })
        .collect();

    // Apply pagination
    let total_count = sorted_matches.len();
    let paginated = apply_pagination(sorted_matches, query);

    // Build stats
    let stats = QueryStats {
        index_used: if query.search.is_some() {
            Some("hybrid_bm25_treegrep_llm".to_string())
        } else {
            Some("treegrep_llm_semantic".to_string())
        },
        rows_scanned: docs_processed,
        rows_returned: paginated.len(),
        search_executed: query.search.is_some(),
        reason_executed: true,
        llm_calls: total_llm_calls,
    };

    let duration_ms = start.elapsed().as_millis() as u64;
    let abstained = sufficiency_trace.abstained;
    let abstain_reason = if abstained {
        Some(sufficiency_trace.reason.clone())
    } else {
        None
    };

    // Assemble and persist the full trace.
    // Each sub-query now has real BM25 hit counts from Phase 1.
    let sub_query_traces: Vec<SubQueryTrace> = std::iter::once(SubQueryTrace {
        text: reason_query.to_string(),
        rationale: "Original query (BM25)".to_string(),
        bm25_hits: orig_candidate_count,
    })
    .chain(sub_queries.iter().enumerate().map(|(sq_idx, sq)| {
        SubQueryTrace {
            text: sq.text.clone(),
            rationale: sq.rationale.clone(),
            bm25_hits: bm25_hits_per_sub_query
                .get(sq_idx + 1)
                .copied()
                .unwrap_or(0),
        }
    }))
    .collect();

    let decomposition_trace = if domain_context.is_some() || !sub_query_traces.is_empty() {
        Some(DecompositionTrace {
            domain_context: domain_context.as_ref().map(|ctx| DomainContextTrace {
                table_name: ctx.table_name.clone(),
                description: ctx.description.clone(),
                vocab_hints: ctx.vocab_hints.clone(),
                context_hints: ctx.context_hints.clone(),
            }),
            sub_queries: sub_query_traces,
        })
    } else {
        None
    };

    let trace = QueryTrace {
        trace_id: trace_id.clone(),
        query: reason_query.to_string(),
        table_id: table_id.clone(),
        created_at: Utc::now(),
        duration_ms,
        decomposition: decomposition_trace,
        bm25_selection: phase1_trace,
        structural_filter: phase2_trace,
        llm_ranking: phase3_trace,
        beam_reasoning: phase4_trace,
        final_results,
        llm_usage,
        rerank_cascade,
        sufficiency: if sufficiency_trace.checked {
            Some(sufficiency_trace)
        } else {
            None
        },
        expansion: Some(expansion_trace),
        stage_timings: Some(stage_timings),
        decisions: decisions_trace,
    };

    if let Err(e) = store.save_trace(&trace) {
        tracing::warn!(trace_id = %trace_id, "Failed to persist query trace: {}", e);
    }

    Ok(QueryResult {
        documents: paginated,
        total_count,
        execution_time_ms: duration_ms,
        stats,
        aggregates: None,
        explain: None,
        trace_id: Some(trace_id),
        abstained,
        abstain_reason,
    })
}

/// Generate a short random ID suffix.
fn uuid_short() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("{:08x}{:04x}", nanos, (nanos ^ 0xABCD) & 0xFFFF)
}

// ==================== Phase 1: Get Candidates ====================

/// Get candidate documents using BM25 or table filter, preserving node-level hit info.
fn get_candidates(
    store: &NodeStore,
    query: &Query,
    reason_query: &str,
    text_index: Option<&TextIndex>,
    table_id: &str,
) -> Result<Vec<CandidateDocument>> {
    if let (Some(ref search_clause), Some(index)) = (&query.search, text_index) {
        let candidates = search_with_bm25(store, index, &search_clause.query, table_id)?;
        return Ok(apply_where_filter(candidates, query));
    }

    if let Some(index) = text_index {
        let results = search_with_bm25(store, index, reason_query, table_id)?;
        if !results.is_empty() {
            let filtered = apply_where_filter(results, query);
            if !filtered.is_empty() {
                return Ok(filtered);
            }
            // All BM25 hits were excluded by WHERE clause; fall through to filter-based scan
        }
    }

    get_candidates_by_filter(store, query, table_id)
}

/// Post-filter BM25 candidates to honour the WHERE clause.
///
/// `search_with_bm25` scopes by `table_id` only, so a query like
/// `WHERE metadata.company = 'Apple Inc.'` would otherwise be ignored and
/// candidates from all companies in the table would flow into deep reasoning.
fn apply_where_filter(candidates: Vec<CandidateDocument>, query: &Query) -> Vec<CandidateDocument> {
    let filter = query.to_search_filter();

    let has_metadata = filter
        .document_metadata
        .as_ref()
        .map(|m| !m.is_empty())
        .unwrap_or(false);
    let has_tags = filter.tags.as_ref().map(|t| !t.is_empty()).unwrap_or(false);
    let has_tags_all = filter
        .tags_all
        .as_ref()
        .map(|t| !t.is_empty())
        .unwrap_or(false);

    if !has_metadata && !has_tags && !has_tags_all {
        return candidates;
    }

    candidates
        .into_iter()
        .filter(|c| {
            if let Some(ref meta_filter) = filter.document_metadata {
                for (key, expected) in meta_filter {
                    match c.document.metadata.get(key) {
                        Some(val) if val == expected => {}
                        _ => return false,
                    }
                }
            }
            if let Some(ref tags) = filter.tags {
                let doc_tags: std::collections::HashSet<_> =
                    c.document.tags.iter().map(|t| t.to_lowercase()).collect();
                if !tags.iter().any(|t| doc_tags.contains(&t.to_lowercase())) {
                    return false;
                }
            }
            if let Some(ref tags_all) = filter.tags_all {
                let doc_tags: std::collections::HashSet<_> =
                    c.document.tags.iter().map(|t| t.to_lowercase()).collect();
                if !tags_all
                    .iter()
                    .all(|t| doc_tags.contains(&t.to_lowercase()))
                {
                    return false;
                }
            }
            true
        })
        .collect()
}

/// Search using BM25 index, preserving per-node hit scores.
fn search_with_bm25(
    store: &NodeStore,
    index: &TextIndex,
    query: &str,
    table_id: &str,
) -> Result<Vec<CandidateDocument>> {
    let results = index.search(query, MAX_CANDIDATES, Some(table_id))?;

    let mut doc_hits: HashMap<String, (f32, Vec<NodeHit>)> = HashMap::new();

    for hit in results {
        let entry = doc_hits
            .entry(hit.document_id.clone())
            .or_insert_with(|| (0.0_f32, Vec::new()));

        entry.0 = entry.0.max(hit.score);
        entry.1.push(NodeHit {
            node_id: hit.node_id,
            title: hit.title,
            score: hit.score,
            snippet: hit.snippet,
            sub_query_idx: 0,
        });
    }

    let mut candidates: Vec<CandidateDocument> = doc_hits
        .into_iter()
        .filter_map(|(doc_id, (best_score, nodes))| {
            store
                .get_document(&doc_id)
                .ok()
                .flatten()
                .map(|doc| CandidateDocument {
                    document: doc,
                    bm25_score: best_score,
                    matched_nodes: nodes,
                    matched_sections: Vec::new(),
                    best_snippet: None,
                })
        })
        .collect();

    candidates.sort_by(|a, b| {
        b.bm25_score
            .partial_cmp(&a.bm25_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    candidates.truncate(MAX_CANDIDATES);

    Ok(candidates)
}

/// Get candidates using filter (for tables without text index).
fn get_candidates_by_filter(
    store: &NodeStore,
    query: &Query,
    table_id: &str,
) -> Result<Vec<CandidateDocument>> {
    let mut filter = query.to_search_filter();
    filter.table_id = Some(table_id.to_string());
    filter.limit = Some(MAX_CANDIDATES.min(SAFE_TABLE_SIZE));
    let docs = store.find_documents(&filter)?;

    Ok(docs
        .into_iter()
        .map(|doc| CandidateDocument {
            document: doc,
            bm25_score: 0.0,
            matched_nodes: Vec::new(),
            matched_sections: Vec::new(),
            best_snippet: None,
        })
        .collect())
}

/// Concatenate title / snippet text from the top BM25 candidates for coverage checks.
fn build_coverage_text(candidates: &[CandidateDocument], top_k: usize) -> String {
    let mut parts = Vec::new();
    for c in candidates.iter().take(top_k) {
        parts.push(c.document.title.clone());
        for hit in &c.matched_nodes {
            parts.push(hit.title.clone());
            if let Some(ref snip) = hit.snippet {
                parts.push(snip.clone());
            }
        }
        for section in &c.matched_sections {
            parts.push(section.clone());
        }
    }
    parts.join("\n")
}

// ==================== Phase 2: Structural Filtering ====================

/// Phase 2: Apply recursive tree-grep with trace data collection.
fn apply_tree_grep_filter_with_trace(
    store: &NodeStore,
    candidates: Vec<CandidateDocument>,
    terms: &[WeightedTerm],
    target_docs: usize,
) -> (Vec<CandidateDocument>, Vec<TreeGrepScoreTrace>) {
    let initial_count = candidates.len();
    let mut score_traces: Vec<TreeGrepScoreTrace> = Vec::new();

    let mut scored: Vec<(CandidateDocument, f32)> = candidates
        .into_iter()
        .map(|mut c| {
            let grep_result =
                tree_grep::tree_grep_weighted(store, &c.document.id, terms).unwrap_or_default();

            c.matched_sections = grep_result
                .matched_nodes
                .iter()
                .filter(|h| h.title_match)
                .map(|h| h.title.clone())
                .collect();

            c.best_snippet = c
                .matched_nodes
                .iter()
                .max_by(|a, b| {
                    a.score
                        .partial_cmp(&b.score)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
                .and_then(|hit| hit.snippet.clone());

            let bm25_weight = 0.4;
            let grep_weight = 0.6;
            let combined = c.bm25_score * bm25_weight + grep_result.structural_score * grep_weight;

            score_traces.push(TreeGrepScoreTrace {
                document_id: c.document.id.clone(),
                document_title: c.document.title.clone(),
                combined_score: combined,
                matched_sections: c.matched_sections.clone(),
            });

            (c, combined)
        })
        .collect();

    scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    score_traces.sort_by(|a, b| {
        b.combined_score
            .partial_cmp(&a.combined_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    // Drop candidates with zero combined score (no BM25 or structural match)
    scored.retain(|(_, score)| *score > 0.0);

    if scored.is_empty() && initial_count > 0 {
        tracing::debug!("Tree-grep filtered all candidates; skipping truncation");
    }

    // Keep at most target_docs * 3 candidates for the Phase 3 LLM prompt.
    let cap = (target_docs * 3).clamp(10, MAX_CANDIDATES);
    scored.truncate(cap);

    let filtered = scored.into_iter().map(|(c, _)| c).collect();
    (filtered, score_traces)
}

// ==================== Phase 3: Rank by Summary ====================

/// Phase 3: Rank documents by their summaries using LLM, returning trace data alongside results.
async fn rank_documents_by_summary_with_trace<R: ReasoningEngine>(
    store: &NodeStore,
    candidates: Vec<CandidateDocument>,
    reason_query: &str,
    target_docs: usize,
    reasoner: &Arc<R>,
) -> (
    Vec<CandidateDocument>,
    Vec<crate::trace::DocumentRankingTrace>,
) {
    let skip_threshold = target_docs + (target_docs / 2).max(2);
    if candidates.len() <= skip_threshold {
        let traces = candidates
            .iter()
            .take(target_docs)
            .map(|c| crate::trace::DocumentRankingTrace {
                document_id: c.document.id.clone(),
                document_title: c.document.title.clone(),
                relevance: 0.5,
                reasoning: "Skipped LLM ranking (below threshold)".to_string(),
            })
            .collect();
        let ranked = candidates.into_iter().take(target_docs).collect();
        return (ranked, traces);
    }

    let doc_summaries: Vec<DocumentSummary> = candidates
        .iter()
        .filter_map(|c| {
            let root = store.get_root_node(&c.document.id).ok()??;
            Some(DocumentSummary {
                id: c.document.id.clone(),
                title: c.document.title.clone(),
                summary: root.summary.clone(),
                tags: c.document.tags.clone(),
                matched_sections: c.matched_sections.clone(),
                best_snippet: c.best_snippet.clone(),
            })
        })
        .collect();

    if doc_summaries.is_empty() {
        let ranked = candidates.into_iter().take(target_docs).collect();
        return (ranked, vec![]);
    }

    let rankings = match reasoner
        .rank_documents(reason_query, &doc_summaries, target_docs)
        .await
    {
        Ok(r) => {
            reasoner.mark_retrieval_healthy();
            r
        }
        Err(e) => {
            tracing::warn!("LLM ranking failed, using fallback ordering: {}", e);
            reasoner.mark_retrieval_unhealthy();
            doc_summaries
                .iter()
                .take(target_docs)
                .map(|d| crate::llm::DocumentRanking {
                    document_id: d.id.clone(),
                    relevance: 0.5,
                    reasoning: "Fallback".to_string(),
                })
                .collect()
        }
    };

    let ranking_traces = rankings
        .iter()
        .filter_map(|r| {
            candidates
                .iter()
                .find(|c| c.document.id == r.document_id)
                .map(|c| crate::trace::DocumentRankingTrace {
                    document_id: r.document_id.clone(),
                    document_title: c.document.title.clone(),
                    relevance: r.relevance,
                    reasoning: r.reasoning.clone(),
                })
        })
        .collect();

    let ranked_ids: std::collections::HashSet<_> =
        rankings.iter().map(|r| r.document_id.as_str()).collect();
    let ranked = candidates
        .into_iter()
        .filter(|c| ranked_ids.contains(c.document.id.as_str()))
        .collect();

    (ranked, ranking_traces)
}

// ==================== Phase 4: Parallel Reasoning ====================

/// Scope a query string to a specific document so the LLM evaluates nodes as
/// "contributing to" the answer rather than "fully answering" it.
fn scope_query_for_doc(query: &str, doc_title: &str) -> String {
    if doc_title.is_empty() {
        query.to_string()
    } else {
        format!(
            "{}\n[Document context: searching within '{}'. Content that addresses any part of the above query for this document's subject is relevant.]",
            query, doc_title
        )
    }
}

/// Merge multiple `SearchResponse` results into one.
///
/// For nodes that appear in more than one response the highest confidence
/// score wins.  Stats are summed across all responses.
fn merge_search_responses(
    responses: impl IntoIterator<Item = crate::engine::SearchResponse>,
) -> crate::engine::SearchResponse {
    use crate::engine::{SearchResponse, TraversalStats};
    use std::collections::HashMap as HM;

    let mut by_node: HM<String, crate::engine::SearchResult> = HM::new();
    let mut stats = TraversalStats::default();

    for resp in responses {
        stats.nodes_visited += resp.stats.nodes_visited;
        stats.nodes_pruned += resp.stats.nodes_pruned;
        stats.llm_calls += resp.stats.llm_calls;
        stats.depth_reached = stats.depth_reached.max(resp.stats.depth_reached);
        stats.rerank_candidates += resp.stats.rerank_candidates;
        stats.rerank_escalated += resp.stats.rerank_escalated;
        stats.rerank_top_score = stats.rerank_top_score.max(resp.stats.rerank_top_score);
        stats.traversal_decision_ms = stats
            .traversal_decision_ms
            .saturating_add(resp.stats.traversal_decision_ms);
        stats.verify_ms = stats.verify_ms.saturating_add(resp.stats.verify_ms);

        for result in resp.results {
            by_node
                .entry(result.node_id.clone())
                .and_modify(|existing| {
                    if result.confidence > existing.confidence {
                        *existing = result.clone();
                    }
                })
                .or_insert(result);
        }
    }

    let mut results: Vec<_> = by_node.into_values().collect();
    results.sort_by(|a, b| {
        b.confidence
            .partial_cmp(&a.confidence)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    SearchResponse { results, stats }
}

/// Phase 4: Execute deep reasoning on documents in parallel, collecting beam trace data.
///
/// For documents where Phase 1 already found specific BM25 node hits, we
/// directly verify those hits (sorted by BM25 score) instead of traversing
/// the entire document tree.
///
/// When `sub_queries` is non-empty, node hits found exclusively by a sub-query
/// (sub_query_idx > 0) are verified using that sub-query's text rather than the
/// original query.  This prevents vocabulary-mismatched nodes from being scored
/// against an unrelated query string.
async fn execute_parallel_reasoning_with_trace<R: ReasoningEngine + Send + Sync + 'static>(
    engine: &SearchEngine<R>,
    candidates: Vec<CandidateDocument>,
    reason_query: &str,
    sub_queries: &[SubQuery],
    min_confidence: Option<f32>,
    query: &Query,
    progress_tx: &Option<mpsc::Sender<ReasonProgress>>,
) -> (
    Vec<DocumentMatch>,
    usize,
    usize,
    Vec<BeamDocumentTrace>,
    CascadeStats,
) {
    use std::sync::atomic::{AtomicBool, Ordering};

    let total_docs = candidates.len();
    let mut all_matches: Vec<DocumentMatch> = Vec::new();
    let mut total_llm_calls = 1;
    let mut cascade_stats = CascadeStats::default();
    let mut docs_completed: usize = 0;
    let mut beam_doc_traces: Vec<BeamDocumentTrace> = Vec::new();
    let target_results = query.limit.as_ref().map(|l| l.count).unwrap_or(10);
    let sub_query_count = sub_queries.len();

    // Maximum BM25 node hits to send directly to batch_verify per document.
    // Sorted by BM25 score so the most keyword-relevant nodes are picked first.
    const MAX_BM25_DIRECT: usize = 25;

    let cancel = Arc::new(AtomicBool::new(false));

    for chunk in candidates.chunks(MAX_CONCURRENT) {
        if cancel.load(Ordering::Relaxed) {
            break;
        }

        // Build per-document futures.  Each document gets:
        //   1. A primary search with the original (doc-scoped) query
        //      using the original-query BM25 hits (sub_query_idx == 0).
        //   2. One supplementary verify call per sub-query for any node
        //      hits that were found *only* by that sub-query (sub_query_idx > 0
        //      and not already covered by primary hits).
        // All calls run in parallel; results are merged by node_id.
        let futures: Vec<_> = chunk
            .iter()
            .map(|candidate| {
                let doc = candidate.document.clone();

                // Original-query hits (sub_query_idx == 0)
                let mut primary_hits: Vec<(String, f32)> = candidate
                    .matched_nodes
                    .iter()
                    .filter(|h| h.sub_query_idx == 0)
                    .map(|h| (h.node_id.clone(), h.score))
                    .collect();
                primary_hits
                    .sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                primary_hits.truncate(MAX_BM25_DIRECT);

                let primary_node_ids: std::collections::HashSet<String> =
                    primary_hits.iter().map(|(id, _)| id.clone()).collect();

                // Sub-query hits: nodes NOT already in primary_hits, grouped by sub-query index.
                let supp_groups: Vec<(String, Vec<(String, f32)>)> = sub_queries
                    .iter()
                    .enumerate()
                    .filter_map(|(sq_idx, sq)| {
                        let mut hits: Vec<(String, f32)> = candidate
                            .matched_nodes
                            .iter()
                            .filter(|h| {
                                h.sub_query_idx == sq_idx + 1
                                    && !primary_node_ids.contains(&h.node_id)
                            })
                            .map(|h| (h.node_id.clone(), h.score))
                            .collect();
                        if hits.is_empty() {
                            return None;
                        }
                        hits.sort_by(|a, b| {
                            b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
                        });
                        hits.truncate(MAX_BM25_DIRECT);
                        Some((scope_query_for_doc(&sq.text, &doc.title), hits))
                    })
                    .collect();

                let doc_scoped_query = scope_query_for_doc(reason_query, &doc.title);
                let cancel = cancel.clone();
                let engine = engine.clone();

                async move {
                    // 1. Primary search
                    let primary_result = if !primary_hits.is_empty() {
                        engine
                            .verify_bm25_hits(
                                &doc_scoped_query,
                                &doc.id,
                                primary_hits,
                                cancel.clone(),
                            )
                            .await
                            .ok()
                    } else if supp_groups.is_empty() {
                        // No hits from any query — full tree traversal with original.
                        engine
                            .search_document_with_cancel(&doc_scoped_query, &doc.id, cancel.clone())
                            .await
                            .ok()
                    } else {
                        // No original-query hits but sub-query hits exist: skip tree
                        // traversal (it would use wrong vocabulary).
                        None
                    };

                    // 2. Supplementary per-sub-query verification
                    let supp_futures: Vec<_> = supp_groups
                        .into_iter()
                        .map(|(sq_scoped, sq_hits)| {
                            let engine = engine.clone();
                            let doc_id = doc.id.clone();
                            let cancel = cancel.clone();
                            async move {
                                engine
                                    .verify_bm25_hits(&sq_scoped, &doc_id, sq_hits, cancel)
                                    .await
                                    .ok()
                            }
                        })
                        .collect();
                    let supp_results = join_all(supp_futures).await;

                    // 3. Merge primary + supplementary into one SearchResponse
                    let merged = merge_search_responses(
                        primary_result
                            .into_iter()
                            .chain(supp_results.into_iter().flatten()),
                    );

                    (
                        doc,
                        Ok::<crate::engine::SearchResponse, crate::error::ReasonError>(merged),
                    )
                }
            })
            .collect();

        let results = join_all(futures).await;

        for (doc, search_result) in results {
            docs_completed += 1;

            send_progress(
                progress_tx,
                ReasonProgress {
                    phase: ReasonPhase::Reasoning,
                    status: ReasonPhaseStatus::Progress,
                    message: format!(
                        "Analyzing document {}/{}: '{}'",
                        docs_completed, total_docs, doc.title
                    ),
                    detail: Some(serde_json::json!({
                        "current": docs_completed,
                        "total": total_docs,
                        "doc_title": doc.title,
                    })),
                },
            )
            .await;

            // Fetch document-level summary once per document for context enrichment.
            let document_summary: Option<String> = engine
                .store()
                .get_root_node(&doc.id)
                .ok()
                .flatten()
                .map(|root| root.summary)
                .filter(|s| !s.is_empty());

            match search_result {
                Ok(response) => {
                    total_llm_calls += response.stats.llm_calls;
                    cascade_stats.candidates += response.stats.rerank_candidates;
                    cascade_stats.escalated += response.stats.rerank_escalated;
                    cascade_stats.top_score =
                        cascade_stats.top_score.max(response.stats.rerank_top_score);
                    cascade_stats.traversal_decision_ms = cascade_stats
                        .traversal_decision_ms
                        .saturating_add(response.stats.traversal_decision_ms);
                    cascade_stats.verify_ms = cascade_stats
                        .verify_ms
                        .saturating_add(response.stats.verify_ms);

                    let mut nodes_for_doc: Vec<MatchedNode> = Vec::new();
                    let mut best_confidence: f32 = 0.0;

                    // Build per-document beam trace from SearchResults
                    let relevant_leaves: Vec<LeafVerificationTrace> = response
                        .results
                        .iter()
                        .map(|r| LeafVerificationTrace {
                            node_id: r.node_id.clone(),
                            node_title: r.title.clone(),
                            is_relevant: r.confidence >= min_confidence.unwrap_or(0.3),
                            confidence: r.confidence,
                            path: r.path.clone(),
                            reasoning_steps: r
                                .reasoning_trace
                                .iter()
                                .map(|step| BeamReasoningStep {
                                    node_title: step.node_title.clone(),
                                    decision: step.decision.clone(),
                                    confidence: step.confidence,
                                })
                                .collect(),
                        })
                        .collect();

                    beam_doc_traces.push(BeamDocumentTrace {
                        document_id: doc.id.clone(),
                        document_title: doc.title.clone(),
                        nodes_visited: response.stats.nodes_visited,
                        nodes_pruned: response.stats.nodes_pruned,
                        llm_calls: response.stats.llm_calls,
                        relevant_leaves,
                    });

                    for result in response.results {
                        if let Some(min_conf) = min_confidence {
                            if result.confidence < min_conf {
                                continue;
                            }
                        }

                        best_confidence = best_confidence.max(result.confidence);
                        nodes_for_doc.push(MatchedNode {
                            node_id: result.node_id,
                            title: result.title,
                            content: result.content,
                            path: result.path,
                            confidence: result.confidence,
                            reasoning_trace: result.reasoning_trace,
                            cross_ref_sections: result.cross_ref_sections,
                        });
                    }

                    if !nodes_for_doc.is_empty() {
                        all_matches.push(DocumentMatch {
                            document: doc.clone(),
                            score: Some(best_confidence),
                            matched_nodes: nodes_for_doc,
                            highlights: vec![],
                            confidence: Some(best_confidence),
                            document_summary: document_summary.clone(),
                        });

                        // Scale the early-cancel threshold by sub-query count so we
                        // keep exploring until all sub-conditions are represented.
                        let cancel_threshold = target_results * sub_query_count.clamp(1, 3);
                        if all_matches.len() >= cancel_threshold {
                            cancel.store(true, Ordering::Relaxed);
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(
                        doc_id = %doc.id,
                        doc_title = %doc.title,
                        "LLM search failed for document: {}",
                        e
                    );
                }
            }
        }

        if should_terminate_early(&all_matches, min_confidence, query, sub_query_count) {
            break;
        }
    }

    let docs_processed = total_docs.min(all_matches.len() + MAX_CONCURRENT);
    (
        all_matches,
        total_llm_calls,
        docs_processed,
        beam_doc_traces,
        cascade_stats,
    )
}

/// Check if we should terminate early (enough high-confidence results).
///
/// For multi-condition queries the threshold is scaled by `sub_query_count`
/// so we keep searching until results for all sub-conditions have been found.
fn should_terminate_early(
    matches: &[DocumentMatch],
    min_confidence: Option<f32>,
    query: &Query,
    sub_query_count: usize,
) -> bool {
    let target_results = query.limit.as_ref().map(|l| l.count).unwrap_or(10);
    // Scale termination target by sub-query count (capped at 3x to avoid
    // never terminating on very large decompositions).
    let effective_target = target_results * sub_query_count.clamp(1, 3);
    let high_confidence_count = matches
        .iter()
        .filter(|m| m.confidence.unwrap_or(0.0) >= min_confidence.unwrap_or(0.3))
        .count();
    high_confidence_count >= effective_target * 2
}

/// Apply pagination to results.
fn apply_pagination(matches: Vec<DocumentMatch>, query: &Query) -> Vec<DocumentMatch> {
    if let Some(ref limit) = query.limit {
        let offset = limit.offset.unwrap_or(0);
        matches.into_iter().skip(offset).take(limit.count).collect()
    } else {
        matches
    }
}
