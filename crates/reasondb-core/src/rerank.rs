//! Local cross-encoder reranker cascade (optional).
//!
//! Default build has **no** ONNX/model download dependency so CI stays green.
//! Enable with `--features reranker` to pull in `fastembed` + `hf-hub`.
//!
//! ## Model choice (review)
//!
//! Preferred review target was **Qwen3-Reranker-0.6B**. That model is a generative
//! yes/no scorer (chat template + last-token yes/no logits). It is **not** in
//! fastembed's `RerankerModel` enum, and community ONNX exports need a custom
//! `ort` + tokenizer path that is brittle on CPU CI. So it is **not** the default.
//!
//! Default: **BAAI/bge-reranker-v2-m3** as an INT8 ONNX from
//! `onnx-community/bge-reranker-v2-m3-ONNX` (`onnx/model_int8.onnx`, **~571 MB**
//! download). Stock fastembed `BGERerankerV2M3` pulls FP32 `model.onnx` +
//! `model.onnx.data` (**~2.27 GB**) which blows past the ~2 GB RSS budget — we
//! deliberately load the INT8 graph via `UserDefinedRerankingModel` instead.
//!
//! Also supported: `BAAI/bge-reranker-base` via fastembed (`~279 MB` INT8 ONNX
//! from the Xenova/fastembed cache path).
//!
//! Configure with `REASONDB_RERANK_MODEL` (see [`RerankerModelId`]).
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

/// Identifiers for built-in local reranker models.
///
/// Parsed from `REASONDB_RERANK_MODEL` (case-insensitive aliases accepted).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RerankerModelId {
    /// BAAI/bge-reranker-v2-m3 INT8 ONNX (~571 MB download). **Default.**
    #[default]
    BgeV2M3,
    /// BAAI/bge-reranker-base via fastembed (~279 MB download).
    BgeBase,
}

impl RerankerModelId {
    /// Human-readable HF / docs name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BgeV2M3 => "BAAI/bge-reranker-v2-m3",
            Self::BgeBase => "BAAI/bge-reranker-base",
        }
    }

    /// Approximate ONNX download size for docs / operators.
    pub fn download_size_hint(self) -> &'static str {
        match self {
            Self::BgeV2M3 => "~571 MB (INT8 ONNX from onnx-community/bge-reranker-v2-m3-ONNX)",
            Self::BgeBase => "~279 MB (fastembed / BGERerankerBase ONNX)",
        }
    }

    /// Default cascade confidence threshold for this model.
    ///
    /// Both models emit **raw logits** (not probabilities), so their useful
    /// thresholds live on different scales. `REASONDB_RERANK_THRESHOLD`
    /// overrides this.
    ///
    /// - `BgeBase`: `0.55` (original default).
    /// - `BgeV2M3`: `6.5`, calibrated on the 12 insurance REASON cases
    ///   (see `docs/benchmarks.md`): top-of-batch logits range from about -1 to 8.2,
    ///   and 6.5 escalates about 40% of candidates.
    pub fn default_confidence_threshold(self) -> f32 {
        match self {
            Self::BgeV2M3 => 6.5,
            Self::BgeBase => 0.55,
        }
    }

    /// Parse env/config aliases.
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().to_lowercase();
        let s = s.strip_prefix("baai/").unwrap_or(&s);
        match s {
            "bge-reranker-v2-m3" | "bge_reranker_v2_m3" | "bgev2m3" | "v2-m3" | "v2m3"
            | "default" => Some(Self::BgeV2M3),
            "bge-reranker-base" | "bge_reranker_base" | "bgebase" | "base" => Some(Self::BgeBase),
            _ => None,
        }
    }

    /// Resolve from `REASONDB_RERANK_MODEL`, defaulting to [`Self::BgeV2M3`].
    pub fn from_env() -> Self {
        std::env::var("REASONDB_RERANK_MODEL")
            .ok()
            .as_deref()
            .and_then(Self::parse)
            .unwrap_or_default()
    }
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
    use std::path::PathBuf;
    use std::sync::Mutex;

    use fastembed::{
        OnnxSource, RerankInitOptions, RerankInitOptionsUserDefined, TextRerank, TokenizerFiles,
        UserDefinedRerankingModel,
    };

    /// HF repo that hosts the INT8 ONNX for bge-reranker-v2-m3.
    pub const V2_M3_INT8_REPO: &str = "onnx-community/bge-reranker-v2-m3-ONNX";
    pub const V2_M3_INT8_ONNX: &str = "onnx/model_int8.onnx";

    /// fastembed TextRerank wrapper (CPU). Loaded lazily on first use.
    pub struct FastembedReranker {
        model: Mutex<TextRerank>,
    }

    impl FastembedReranker {
        pub fn load(id: RerankerModelId) -> Result<Self, String> {
            let model = match id {
                RerankerModelId::BgeBase => load_bge_base()?,
                RerankerModelId::BgeV2M3 => load_bge_v2_m3_int8()?,
            };
            Ok(Self {
                model: Mutex::new(model),
            })
        }
    }

    fn load_bge_base() -> Result<TextRerank, String> {
        TextRerank::try_new(
            RerankInitOptions::new(fastembed::RerankerModel::BGERerankerBase)
                .with_show_download_progress(true),
        )
        .map_err(|e| format!("failed to load BGERerankerBase: {e}"))
    }

    fn load_bge_v2_m3_int8() -> Result<TextRerank, String> {
        use hf_hub::api::sync::ApiBuilder;

        let cache_dir = PathBuf::from(fastembed::get_cache_dir());
        let cache = hf_hub::Cache::new(cache_dir);
        let api = ApiBuilder::from_cache(cache)
            .with_progress(true)
            .build()
            .map_err(|e| format!("hf-hub api: {e}"))?;
        let repo = api.model(V2_M3_INT8_REPO.to_string());

        let onnx_path = repo
            .get(V2_M3_INT8_ONNX)
            .map_err(|e| format!("download {V2_M3_INT8_ONNX}: {e}"))?;
        let tokenizer_files = TokenizerFiles {
            tokenizer_file: read_bytes(
                &repo
                    .get("tokenizer.json")
                    .map_err(|e| format!("tokenizer.json: {e}"))?,
            )?,
            config_file: read_bytes(
                &repo
                    .get("config.json")
                    .map_err(|e| format!("config.json: {e}"))?,
            )?,
            special_tokens_map_file: read_bytes(
                &repo
                    .get("special_tokens_map.json")
                    .map_err(|e| format!("special_tokens_map.json: {e}"))?,
            )?,
            tokenizer_config_file: read_bytes(
                &repo
                    .get("tokenizer_config.json")
                    .map_err(|e| format!("tokenizer_config.json: {e}"))?,
            )?,
        };

        let user_model =
            UserDefinedRerankingModel::new(OnnxSource::File(onnx_path), tokenizer_files);
        TextRerank::try_new_from_user_defined(
            user_model,
            RerankInitOptionsUserDefined::default().with_max_length(512),
        )
        .map_err(|e| format!("failed to load bge-reranker-v2-m3 INT8: {e}"))
    }

    fn read_bytes(path: &PathBuf) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))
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

    // RerankInitOptionsUserDefined in fastembed 4.9 is non_exhaustive and has no
    // with_max_length helper — set the field directly.
    trait WithMaxLength {
        fn with_max_length(self, max_length: usize) -> Self;
    }
    impl WithMaxLength for RerankInitOptionsUserDefined {
        fn with_max_length(mut self, max_length: usize) -> Self {
            self.max_length = max_length;
            self
        }
    }
}

/// Build the best available reranker for this build / env.
///
/// With `--features reranker`, loads [`RerankerModelId::from_env`]; on failure
/// falls back to [`LexicalReranker`]. Without the feature, returns lexical.
pub fn default_reranker() -> Box<dyn CrossEncoder> {
    #[cfg(feature = "reranker")]
    {
        let id = RerankerModelId::from_env();
        match fastembed_impl::FastembedReranker::load(id) {
            Ok(m) => {
                tracing::info!(
                    model = id.as_str(),
                    download = id.download_size_hint(),
                    "loaded local cross-encoder reranker"
                );
                Box::new(m)
            }
            Err(e) => {
                tracing::warn!(
                    model = id.as_str(),
                    error = %e,
                    "reranker feature enabled but model load failed; using lexical fallback"
                );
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

/// Active model id when the feature is on (resolved from env at process start
/// of the shared loader). Without the feature this is still the configured id.
pub fn configured_reranker_model() -> RerankerModelId {
    RerankerModelId::from_env()
}

/// Cascade confidence threshold: `REASONDB_RERANK_THRESHOLD` if set and valid,
/// otherwise the per-model default ([`RerankerModelId::default_confidence_threshold`]).
pub fn configured_rerank_threshold() -> f32 {
    std::env::var("REASONDB_RERANK_THRESHOLD")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or_else(|| configured_reranker_model().default_confidence_threshold())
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

    #[test]
    fn model_id_aliases() {
        assert_eq!(
            RerankerModelId::parse("BAAI/bge-reranker-v2-m3"),
            Some(RerankerModelId::BgeV2M3)
        );
        assert_eq!(
            RerankerModelId::parse("bge-reranker-base"),
            Some(RerankerModelId::BgeBase)
        );
        assert_eq!(RerankerModelId::parse("nope"), None);
        assert_eq!(RerankerModelId::default(), RerankerModelId::BgeV2M3);
    }

    #[test]
    fn per_model_default_thresholds() {
        assert!((RerankerModelId::BgeBase.default_confidence_threshold() - 0.55).abs() < 1e-6);
        assert!((RerankerModelId::BgeV2M3.default_confidence_threshold() - 6.5).abs() < 1e-6);
    }
}
