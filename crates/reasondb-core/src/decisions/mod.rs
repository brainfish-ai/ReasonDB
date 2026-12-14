//! Vercel AI Gateway Decisions API client for narrow REASON decisions.
//!
//! When `REASONDB_DECISION_PROVIDER=decisions`, tree traversal, evidence
//! sufficiency, and the expand-gate can use `POST /v1/decisions` instead of
//! chat LLM calls. Generation (query rewrites + final synthesis) stays on the
//! LLM; reranking stays on bge-reranker-v2-m3.

pub mod cache;
pub mod client;
pub mod concurrency;
pub mod config;
pub mod path_cache;
pub mod service;
pub mod types;

pub use cache::{decision_cache_key, DecisionCache, DecisionCacheStats};
pub use client::{per_request_price_usd, DecisionsClient, DECISIONS_SYSTEM_PREFIX};
pub use concurrency::map_with_concurrency;
pub use config::{DecisionConfig, DecisionProviderKind, DEFAULT_DECISION_MODEL};
pub use path_cache::{corpus_version, normalize_query, CachedReasoningPath, PathCache};
pub use service::{
    decisions_active, invalidate_shared_path_cache, try_service_from_env, DecisionsBaseline,
    DecisionsService, EXPAND_GATE_INSTRUCTION, SUFFICIENCY_INSTRUCTION, TRAVERSAL_INSTRUCTION,
};
pub use types::{
    DecisionAnswer, DecisionChoice, DecisionMessage, DecisionQuestion, DecisionScoreLevel,
    DecisionsInput, DecisionsRequest, DecisionsResponse, DecisionsUsage,
};
