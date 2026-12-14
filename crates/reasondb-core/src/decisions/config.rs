//! Environment-driven configuration for the Decisions decision provider.

use crate::llm::defaults::GATEWAY_BASE_URL;

/// Which backend answers narrow REASON decisions (traversal / sufficiency / expand gate).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisionProviderKind {
    /// Existing LLM structured-output path (`decide_next_step`, confidence heuristics).
    Llm,
    /// Vercel AI Gateway OpenAI-compatible `POST /v1/decisions`.
    Decisions,
}

impl DecisionProviderKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Llm => "llm",
            Self::Decisions => "decisions",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "llm" => Some(Self::Llm),
            "decisions" | "decision" | "jev" | "gateway-decisions" => Some(Self::Decisions),
            _ => None,
        }
    }
}

/// Default decisions model on the Vercel AI Gateway (TypeSafe Jev).
pub const DEFAULT_DECISION_MODEL: &str = "typesafe-ai/jev-1.14.0";

/// Configuration for Decisions-backed narrow decision steps.
#[derive(Debug, Clone)]
pub struct DecisionConfig {
    pub provider: DecisionProviderKind,
    pub model: String,
    pub base_url: String,
    /// Bearer token (AI Gateway). Never log this value.
    pub api_key: Option<String>,
    pub timeout_ms: u64,
    /// Max concurrent independent decisions HTTP calls.
    pub concurrency: usize,
    /// Use Decisions for tree traversal / branch selection.
    pub traversal: bool,
    /// Use Decisions for evidence sufficiency.
    pub sufficiency: bool,
    /// Use Decisions as an optional expand-gate (before BM25 heuristic).
    pub expand_gate: bool,
    /// Minimum predicate probability to descend into a child.
    pub traversal_threshold: f32,
    /// Keep at most this many children after scoring (top-k); 0 = beam width only.
    pub traversal_top_k: usize,
    /// Predicate probability at/above which evidence is sufficient.
    pub sufficiency_threshold: f32,
    /// Predicate probability below which we expand (when expand_gate is on).
    pub expand_gate_threshold: f32,
    /// Speculatively start LLM expansion rewrite while the gate decision is in flight.
    pub speculative_expansion: bool,
    /// In-process (+ optional disk) decision answer cache.
    pub cache_enabled: bool,
    pub cache_size: usize,
    pub cache_ttl_secs: u64,
    /// Optional directory for persisted decision cache files.
    pub cache_dir: Option<String>,
    /// Reasoning-path cache (normalized query → selected node ids).
    pub path_cache_enabled: bool,
    pub path_cache_size: usize,
    pub path_cache_ttl_secs: u64,
}

impl Default for DecisionConfig {
    fn default() -> Self {
        Self {
            // Default to Gateway Decisions (Jev); falls back to LLM on errors.
            provider: DecisionProviderKind::Decisions,
            model: DEFAULT_DECISION_MODEL.to_string(),
            base_url: GATEWAY_BASE_URL.to_string(),
            api_key: None,
            timeout_ms: 15_000,
            concurrency: 8,
            // Steps enabled when provider=decisions (the default).
            traversal: true,
            sufficiency: true,
            expand_gate: true,
            traversal_threshold: 0.35,
            traversal_top_k: 0,
            sufficiency_threshold: 0.55,
            expand_gate_threshold: 0.45,
            speculative_expansion: false,
            cache_enabled: true,
            cache_size: 4096,
            cache_ttl_secs: 3600,
            cache_dir: None,
            path_cache_enabled: false,
            path_cache_size: 1024,
            path_cache_ttl_secs: 3600,
        }
    }
}

impl DecisionConfig {
    /// Load from environment. Defaults to `decisions` (Jev) when unset.
    pub fn from_env() -> Self {
        let defaults = Self::default();
        let provider = std::env::var("REASONDB_DECISION_PROVIDER")
            .ok()
            .and_then(|v| DecisionProviderKind::parse(&v))
            .unwrap_or(defaults.provider);

        let api_key = std::env::var("AI_GATEWAY_API_KEY")
            .ok()
            .or_else(|| std::env::var("VERCEL_TEAM_TOKEN").ok())
            .or_else(|| std::env::var("REASONDB_LLM_API_KEY").ok())
            .filter(|k| !k.is_empty());

        let base_url = std::env::var("REASONDB_LLM_BASE_URL")
            .ok()
            .or_else(|| std::env::var("AI_GATEWAY_BASE_URL").ok())
            .unwrap_or_else(|| defaults.base_url.clone());

        // Per-step toggles: when unset, follow provider (on for decisions, off for llm).
        let step_default = provider == DecisionProviderKind::Decisions;

        Self {
            provider,
            model: std::env::var("REASONDB_DECISION_MODEL")
                .ok()
                .filter(|m| !m.is_empty())
                .unwrap_or_else(|| defaults.model.clone()),
            base_url,
            api_key,
            timeout_ms: env_u64("REASONDB_DECISION_TIMEOUT_MS", defaults.timeout_ms).max(100),
            concurrency: env_usize("REASONDB_DECISION_CONCURRENCY", defaults.concurrency).max(1),
            traversal: env_bool("REASONDB_DECISION_TRAVERSAL", step_default),
            sufficiency: env_bool("REASONDB_DECISION_SUFFICIENCY", step_default),
            expand_gate: env_bool("REASONDB_DECISION_EXPAND_GATE", step_default),
            // Back-compat aliases from the original Jev brief.
            // REASONDB_JEV_* maps onto the same toggles when the new names are unset.
            // (Handled below via overlay.)
            traversal_threshold: env_f32(
                "REASONDB_DECISION_TRAVERSAL_THRESHOLD",
                defaults.traversal_threshold,
            )
            .clamp(0.0, 1.0),
            traversal_top_k: env_usize(
                "REASONDB_DECISION_TRAVERSAL_TOP_K",
                defaults.traversal_top_k,
            ),
            sufficiency_threshold: env_f32(
                "REASONDB_DECISION_SUFFICIENCY_THRESHOLD",
                defaults.sufficiency_threshold,
            )
            .clamp(0.0, 1.0),
            expand_gate_threshold: env_f32(
                "REASONDB_DECISION_EXPAND_GATE_THRESHOLD",
                defaults.expand_gate_threshold,
            )
            .clamp(0.0, 1.0),
            speculative_expansion: env_bool(
                "REASONDB_SPECULATIVE_EXPANSION",
                defaults.speculative_expansion,
            ),
            cache_enabled: env_bool("REASONDB_DECISION_CACHE", defaults.cache_enabled),
            cache_size: env_usize("REASONDB_DECISION_CACHE_SIZE", defaults.cache_size).max(1),
            cache_ttl_secs: env_u64("REASONDB_DECISION_CACHE_TTL_SECS", defaults.cache_ttl_secs)
                .max(1),
            cache_dir: std::env::var("REASONDB_DECISION_CACHE_DIR")
                .ok()
                .filter(|p| !p.is_empty()),
            path_cache_enabled: env_bool("REASONDB_PATH_CACHE", defaults.path_cache_enabled),
            path_cache_size: env_usize("REASONDB_PATH_CACHE_SIZE", defaults.path_cache_size).max(1),
            path_cache_ttl_secs: env_u64(
                "REASONDB_PATH_CACHE_TTL_SECS",
                defaults.path_cache_ttl_secs,
            )
            .max(1),
        }
        .with_jev_aliases(step_default)
    }

    /// Apply legacy `REASONDB_JEV_*` aliases when the corresponding
    /// `REASONDB_DECISION_*` toggle was not explicitly set.
    fn with_jev_aliases(mut self, step_default: bool) -> Self {
        if std::env::var("REASONDB_DECISION_TRAVERSAL").is_err() {
            if let Some(v) = env_bool_opt("REASONDB_JEV_TRAVERSAL") {
                self.traversal = v;
            } else {
                self.traversal = step_default;
            }
        }
        if std::env::var("REASONDB_DECISION_SUFFICIENCY").is_err() {
            if let Some(v) = env_bool_opt("REASONDB_JEV_SUFFICIENCY") {
                self.sufficiency = v;
            } else {
                self.sufficiency = step_default;
            }
        }
        if std::env::var("REASONDB_DECISION_EXPAND_GATE").is_err() {
            if let Some(v) = env_bool_opt("REASONDB_JEV_EXPAND_GATE") {
                self.expand_gate = v;
            } else {
                self.expand_gate = step_default;
            }
        }
        self
    }

    pub fn decisions_enabled(&self) -> bool {
        self.provider == DecisionProviderKind::Decisions
    }

    pub fn has_credentials(&self) -> bool {
        self.api_key.as_ref().is_some_and(|k| !k.is_empty())
    }
}

fn env_bool(key: &str, default: bool) -> bool {
    env_bool_opt(key).unwrap_or(default)
}

fn env_bool_opt(key: &str) -> Option<bool> {
    std::env::var(key)
        .ok()
        .map(|v| matches!(v.to_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

fn env_f32(key: &str, default: f32) -> f32 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

fn env_usize(key: &str, default: usize) -> usize {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<usize>().ok())
        .unwrap_or(default)
}

fn env_u64(key: &str, default: u64) -> u64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_provider_aliases() {
        assert_eq!(
            DecisionProviderKind::parse("decisions"),
            Some(DecisionProviderKind::Decisions)
        );
        assert_eq!(
            DecisionProviderKind::parse("jev"),
            Some(DecisionProviderKind::Decisions)
        );
        assert_eq!(
            DecisionProviderKind::parse("llm"),
            Some(DecisionProviderKind::Llm)
        );
        assert!(DecisionProviderKind::parse("nope").is_none());
    }

    #[test]
    fn defaults_use_decisions() {
        let cfg = DecisionConfig::default();
        assert_eq!(cfg.provider, DecisionProviderKind::Decisions);
        assert_eq!(cfg.model, DEFAULT_DECISION_MODEL);
        assert_eq!(cfg.concurrency, 8);
        assert!(!cfg.speculative_expansion);
        assert!(cfg.cache_enabled);
        assert!(!cfg.path_cache_enabled);
        assert!(cfg.traversal);
        assert!(cfg.sufficiency);
        assert!(cfg.expand_gate);
    }
}
