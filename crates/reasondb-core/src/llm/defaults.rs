//! Canonical default model IDs for every LLM provider.
//!
//! This is the **single source of truth** for ReasonDB's built-in defaults.
//! `config.rs`, `provider.rs` helpers, docs, and the README must all agree
//! with these constants. User-supplied `model` overrides always win.
//!
//! ## Why these defaults (as of 2026-12-13)
//!
//! | Provider | Default | Reason |
//! |----------|---------|--------|
//! | OpenAI | `gpt-6-luna` | OpenAI's recommended replacement for `gpt-4o` / `gpt-4o-mini` (shutdown 2027-01-14); cheapest capable GPT-6 tier |
//! | Anthropic | `claude-sonnet-5-5` | Current Sonnet; balances quality and cost for REASON verify/rank |
//! | Anthropic (haiku helper) | `claude-haiku-5-5` | High-volume / cheap path |
//! | Gemini | `gemini-3.5-flash-lite` | Current cheap Flash; `gemini-2.5-flash` retired 2026-12-01, `gemini-1.5-*` long gone |
//! | Vertex | `gemini-3.5-flash-lite` | Same family; `gemini-2.0-flash-001` retired 2026-06-01 |
//! | GLM | `glm-4.7-flash` | Current free/cheap Flash on Zhipu; supersedes `glm-4-flash` |
//! | Kimi | `kimi-k3` | `moonshot-v1-*` deprecated; K3 remains available and cheaper than K3.1 Pro |
//! | Bedrock | `anthropic.claude-haiku-5-5` | `claude-3-sonnet` EOL on Bedrock (2026-11); Haiku 5.5 is the cheap capable default |
//! | Gateway | `openai/gpt-6-luna` | Vercel AI Gateway OpenAI-compatible id for the OpenAI cheap default |
//! | Ollama | `llama3.3` | Unchanged local default |

/// OpenAI default (cheap, capable).
pub const OPENAI: &str = "gpt-6-luna";

/// Anthropic default Sonnet.
pub const ANTHROPIC: &str = "claude-sonnet-5-5";

/// Anthropic Haiku helper default.
pub const ANTHROPIC_HAIKU: &str = "claude-haiku-5-5";

/// Google Gemini API default.
pub const GEMINI: &str = "gemini-3.5-flash-lite";

/// Google Gemini "pro"/stronger helper (current Flash flagship tier).
pub const GEMINI_PRO: &str = "gemini-3.8-flash";

/// Zhipu GLM default.
pub const GLM: &str = "glm-4.7-flash";

/// Zhipu GLM stronger helper.
pub const GLM_PLUS: &str = "glm-5.3-flash";

/// Moonshot Kimi default.
pub const KIMI: &str = "kimi-k3";

/// Moonshot Kimi long-context / flagship helper.
pub const KIMI_LONG: &str = "kimi-k3.1-pro";

/// Ollama local default.
pub const OLLAMA: &str = "llama3.3";

/// Google Vertex AI default (Gemini model id on the OpenAI-compatible endpoint).
pub const VERTEX: &str = "gemini-3.5-flash-lite";

/// AWS Bedrock default (Anthropic Haiku 5.5).
pub const BEDROCK: &str = "anthropic.claude-haiku-5-5";

/// Vercel AI Gateway default (provider-prefixed OpenAI-compatible id).
pub const GATEWAY: &str = "openai/gpt-6-luna";

/// Default Vercel AI Gateway OpenAI-compatible base URL.
pub const GATEWAY_BASE_URL: &str = "https://ai-gateway.vercel.sh/v1";

/// Previous OpenAI default retained for benchmark comparisons / migration notes.
pub const LEGACY_OPENAI: &str = "gpt-4o";

/// Previous OpenAI default as a Gateway model id.
pub const LEGACY_OPENAI_GATEWAY: &str = "openai/gpt-4o";

/// Resolve `model.as_deref().unwrap_or(default)` without allocating when present.
pub fn model_or(model: &Option<String>, default: &str) -> String {
    model
        .as_ref()
        .filter(|m| !m.is_empty())
        .cloned()
        .unwrap_or_else(|| default.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_nonempty_and_distinct_from_retired_ids() {
        for id in [
            OPENAI,
            ANTHROPIC,
            ANTHROPIC_HAIKU,
            GEMINI,
            GEMINI_PRO,
            GLM,
            GLM_PLUS,
            KIMI,
            KIMI_LONG,
            OLLAMA,
            VERTEX,
            BEDROCK,
            GATEWAY,
        ] {
            assert!(!id.is_empty());
        }
        // Explicitly reject known-retired IDs as defaults.
        assert_ne!(OPENAI, "gpt-4o");
        assert_ne!(GEMINI, "gemini-1.5-flash");
        assert_ne!(GEMINI, "gemini-2.5-flash");
        assert_ne!(VERTEX, "gemini-2.0-flash-001");
        assert_ne!(BEDROCK, "anthropic.claude-3-sonnet-20240229-v1:0");
        assert_ne!(KIMI, "moonshot-v1-8k");
    }

    #[test]
    fn model_or_prefers_override() {
        assert_eq!(model_or(&Some("custom".into()), OPENAI), "custom");
        assert_eq!(model_or(&None, OPENAI), OPENAI);
        assert_eq!(model_or(&Some(String::new()), OPENAI), OPENAI);
    }
}
