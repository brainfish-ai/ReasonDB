//! Local cross-encoder reranker cascade (optional).
//!
//! Default build has **no** ONNX/model download dependency so CI stays green.
//! Enable with `--features reranker` to pull in `fastembed` and load
//! `BGERerankerBase` (BAAI/bge-reranker-base — small, CPU-friendly).
//!
//! We chose **fastembed + BGE reranker-base** over Qwen3-Reranker-0.6B because:
//! - Model download is ~278MB vs multi-GB for larger Qwen rerankers
//! - fastembed ships a maintained Rust API with CPU ONNXRuntime
//! - Reliable cold-start on CI runners when the feature is explicitly enabled
//!
//! The cascade (when `SearchConfig.rerank_cascade = true`):
//! 1. BM25 candidates (optionally enriched with section path + summary text)
//! 2. Local cross-encoder scores full node text
//! 3. LLM verify/traversal only when top score < `rerank_confidence_threshold`

use serde::{Deserialize, Serialize};

/// One candidate to score.
#[derive(Debug, Clone)]
pub struct RerankCandidate {
    pub id: String,
    pub text: String,
}

/// Scored candidate (higher is more relevant).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RerankScore {
    pub id: String,
    pub score: f32,
}

/// Result of a cascade decision for a candidate set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CascadeDecision {
    pub scores: Vec<RerankScore>,
    pub escalate_to_llm: bool,
    pub top_score: f32,
    pub threshold: f32,
}

/// Cross-encoder interface.
pub trait CrossEncoder: Send + Sync {
    fn score(&self, query: &str, candidates: &[RerankCandidate]) -> Vec<RerankScore>;
}

/// No-op encoder used when the `reranker` feature is disabled or cascade is off.
#[derive(Debug, Default, Clone)]
pub struct NullReranker;

impl CrossEncoder for NullReranker {
    fn score(&self, _query: &str, candidates: &[RerankCandidate]) -> Vec<RerankScore> {
        candidates
            .iter()
            .map(|c| RerankScore {
                id: c.id.clone(),
                score: 0.0,
            })
            .collect()
    }
}

/// Lightweight lexical fallback used in tests / when ONNX is unavailable.
/// Scores by overlapping query term frequency (not a real cross-encoder).
#[derive(Debug, Default, Clone)]
pub struct LexicalReranker;

impl CrossEncoder for LexicalReranker {
    fn score(&self, query: &str, candidates: &[RerankCandidate]) -> Vec<RerankScore> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| t.len() > 2)
            .collect();
        let mut scored: Vec<RerankScore> = candidates
            .iter()
            .map(|c| {
                let lower = c.text.to_lowercase();
                let hits = terms.iter().filter(|t| lower.contains(t.as_str())).count();
                let score = if terms.is_empty() {
                    0.0
                } else {
                    hits as f32 / terms.len() as f32
                };
                RerankScore {
                    id: c.id.clone(),
                    score,
                }
            })
            .collect();
        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored
    }
}

/// Decide whether to escalate to the LLM based on top rerank score.
pub fn cascade_decide(scores: Vec<RerankScore>, threshold: f32) -> CascadeDecision {
    let top_score = scores.first().map(|s| s.score).unwrap_or(0.0);
    CascadeDecision {
        escalate_to_llm: top_score < threshold,
        top_score,
        threshold,
        scores,
    }
}

#[cfg(feature = "reranker")]
mod fastembed_impl {
    use super::*;
    use std::sync::Mutex;

    /// fastembed BGE reranker (CPU). Loaded lazily on first use.
    pub struct FastembedReranker {
        model: Mutex<fastembed::TextRerank>,
    }

    impl FastembedReranker {
        pub fn bge_base() -> Result<Self, String> {
            use fastembed::{RerankInitOptions, TextRerank};
            // Prefer Base over v2-m3 for smaller download / CI friendliness.
            let model = TextRerank::try_new(
                RerankInitOptions::new(fastembed::RerankerModel::BGERerankerBase)
                    .with_show_download_progress(true),
            )
            .map_err(|e| format!("failed to load BGERerankerBase: {e}"))?;
            Ok(Self {
                model: Mutex::new(model),
            })
        }
    }

    impl CrossEncoder for FastembedReranker {
        fn score(&self, query: &str, candidates: &[RerankCandidate]) -> Vec<RerankScore> {
            if candidates.is_empty() {
                return vec![];
            }
            let docs: Vec<&str> = candidates.iter().map(|c| c.text.as_str()).collect();
            let Ok(model) = self.model.lock() else {
                return NullReranker.score(query, candidates);
            };
            match model.rerank(query, docs, false, Some(8)) {
                Ok(results) => {
                    let mut out: Vec<RerankScore> = results
                        .into_iter()
                        .filter_map(|r| {
                            candidates.get(r.index).map(|c| RerankScore {
                                id: c.id.clone(),
                                score: r.score,
                            })
                        })
                        .collect();
                    out.sort_by(|a, b| {
                        b.score
                            .partial_cmp(&a.score)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    });
                    out
                }
                Err(_) => NullReranker.score(query, candidates),
            }
        }
    }
}

/// Build the best available reranker for this build.
///
/// With `--features reranker`, attempts to load BGERerankerBase; on failure
/// falls back to [`LexicalReranker`]. Without the feature, returns lexical.
pub fn default_reranker() -> Box<dyn CrossEncoder> {
    #[cfg(feature = "reranker")]
    {
        match fastembed_impl::FastembedReranker::bge_base() {
            Ok(m) => Box::new(m),
            Err(e) => {
                tracing::warn!(error = %e, "reranker feature enabled but model load failed; using lexical fallback");
                Box::new(LexicalReranker)
            }
        }
    }
    #[cfg(not(feature = "reranker"))]
    {
        Box::new(LexicalReranker)
    }
}

/// Process-wide shared reranker. The ONNX model is loaded once on first use
/// (loading it per query cost ~15-20 s and several GB of RAM per query).
pub fn shared_reranker() -> &'static dyn CrossEncoder {
    static SHARED: std::sync::OnceLock<Box<dyn CrossEncoder>> = std::sync::OnceLock::new();
    SHARED.get_or_init(default_reranker).as_ref()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexical_ranks_overlapping_text_higher() {
        let r = LexicalReranker;
        let scores = r.score(
            "waiting period income protection",
            &[
                RerankCandidate {
                    id: "a".into(),
                    text: "The waiting period for income protection is 90 days.".into(),
                },
                RerankCandidate {
                    id: "b".into(),
                    text: "Premium rates vary by age.".into(),
                },
            ],
        );
        assert_eq!(scores[0].id, "a");
        assert!(scores[0].score > scores[1].score);
    }

    #[test]
    fn cascade_escalates_below_threshold() {
        let scores = vec![RerankScore {
            id: "x".into(),
            score: 0.2,
        }];
        let d = cascade_decide(scores, 0.55);
        assert!(d.escalate_to_llm);
        assert!((d.top_score - 0.2).abs() < f32::EPSILON);
    }

    #[test]
    fn cascade_skips_llm_when_confident() {
        let scores = vec![RerankScore {
            id: "x".into(),
            score: 0.9,
        }];
        let d = cascade_decide(scores, 0.55);
        assert!(!d.escalate_to_llm);
    }
}
