//! LLM configuration types
//!
//! Serializable configuration for LLM providers, stored in the database
//! and updatable at runtime via the API.

use serde::{Deserialize, Serialize};

use super::provider::LLMProvider;
use crate::error::{ReasonError, Result};

/// Provider-specific and general LLM options
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LlmOptions {
    /// Temperature (0.0 = deterministic, 1.0 = creative). None = provider default.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub temperature: Option<f32>,
    /// Max output tokens. None = provider default.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub max_tokens: Option<u64>,
    /// System prompt override. None = use built-in prompts.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub system_prompt: Option<String>,
    /// Top-p nucleus sampling. None = provider default.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub top_p: Option<f32>,
    /// Frequency penalty (-2.0 to 2.0). None = provider default.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub frequency_penalty: Option<f32>,
    /// Presence penalty (-2.0 to 2.0). None = provider default.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub presence_penalty: Option<f32>,
    /// Disable extended thinking (Kimi K2.5, future thinking models).
    #[serde(default)]
    pub disable_thinking: bool,
}

/// Configuration for a single LLM model (provider + credentials + options)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmModelConfig {
    /// Provider name: "openai", "anthropic", "gemini", "glm", "kimi", "ollama", "vertex", "bedrock", "gateway"
    pub provider: String,
    /// API key (not required for Ollama)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub api_key: Option<String>,
    /// Model name override. None = provider default.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub model: Option<String>,
    /// Base URL override (primarily for Ollama, required for Vertex)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub base_url: Option<String>,
    /// Region (for AWS Bedrock; falls back to AWS_REGION env if unset)
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub region: Option<String>,
    /// LLM options (temperature, max_tokens, etc.)
    #[serde(default)]
    pub options: LlmOptions,
}

impl LlmModelConfig {
    /// Convert this config into an `LLMProvider` enum variant.
    pub fn to_provider(&self) -> Result<LLMProvider> {
        use super::defaults::{self, model_or, GATEWAY_BASE_URL};

        match self.provider.to_lowercase().as_str() {
            "openai" => {
                let key = self.api_key.clone().ok_or_else(|| {
                    ReasonError::Config("OpenAI requires an API key".into())
                })?;
                Ok(LLMProvider::OpenAI {
                    api_key: key,
                    model: model_or(&self.model, defaults::OPENAI),
                })
            }
            "anthropic" => {
                let key = self.api_key.clone().ok_or_else(|| {
                    ReasonError::Config("Anthropic requires an API key".into())
                })?;
                Ok(LLMProvider::Anthropic {
                    api_key: key,
                    model: model_or(&self.model, defaults::ANTHROPIC),
                })
            }
            "gemini" => {
                let key = self.api_key.clone().ok_or_else(|| {
                    ReasonError::Config("Gemini requires an API key".into())
                })?;
                Ok(LLMProvider::Gemini {
                    api_key: key,
                    model: model_or(&self.model, defaults::GEMINI),
                })
            }
            "glm" => {
                let key = self.api_key.clone().ok_or_else(|| {
                    ReasonError::Config("GLM requires an API key".into())
                })?;
                Ok(LLMProvider::Glm {
                    api_key: key,
                    model: model_or(&self.model, defaults::GLM),
                })
            }
            "kimi" => {
                let key = self.api_key.clone().ok_or_else(|| {
                    ReasonError::Config("Kimi requires an API key".into())
                })?;
                Ok(LLMProvider::Kimi {
                    api_key: key,
                    model: model_or(&self.model, defaults::KIMI),
                })
            }
            "ollama" => {
                let base_url = self
                    .base_url
                    .clone()
                    .unwrap_or_else(|| "http://localhost:11434/v1".to_string());
                Ok(LLMProvider::Ollama {
                    base_url,
                    model: model_or(&self.model, defaults::OLLAMA),
                })
            }
            "vertex" => {
                let base_url = self.base_url.clone().ok_or_else(|| {
                    ReasonError::Config("Vertex requires base_url (e.g. https://LOCATION-aiplatform.googleapis.com/v1/projects/PROJECT/locations/LOCATION/endpoints/openapi)".into())
                })?;
                let key = self.api_key.clone().ok_or_else(|| {
                    ReasonError::Config("Vertex requires an API key (Google Cloud access token)".into())
                })?;
                Ok(LLMProvider::Vertex {
                    base_url,
                    api_key: key,
                    model: model_or(&self.model, defaults::VERTEX),
                })
            }
            "bedrock" => {
                let region = self
                    .region
                    .clone()
                    .or_else(|| std::env::var("AWS_REGION").ok())
                    .ok_or_else(|| {
                        ReasonError::Config("Bedrock requires region (set in config or AWS_REGION)".into())
                    })?;
                Ok(LLMProvider::Bedrock {
                    region,
                    model: model_or(&self.model, defaults::BEDROCK),
                })
            }
            "gateway" | "vercel" | "ai-gateway" | "vercel-ai-gateway" => {
                let key = self
                    .api_key
                    .clone()
                    .or_else(|| std::env::var("AI_GATEWAY_API_KEY").ok())
                    .or_else(|| std::env::var("VERCEL_TEAM_TOKEN").ok())
                    .ok_or_else(|| {
                        ReasonError::Config(
                            "Vercel AI Gateway requires an API key (config api_key, AI_GATEWAY_API_KEY, or VERCEL_TEAM_TOKEN)"
                                .into(),
                        )
                    })?;
                let base_url = self
                    .base_url
                    .clone()
                    .unwrap_or_else(|| GATEWAY_BASE_URL.to_string());
                Ok(LLMProvider::Gateway {
                    base_url,
                    api_key: key,
                    model: model_or(&self.model, defaults::GATEWAY),
                })
            }
            other => Err(ReasonError::Config(format!(
                "Unknown LLM provider: '{}'. Supported: openai, anthropic, gemini, glm, kimi, ollama, vertex, bedrock, gateway",
                other
            ))),
        }
    }

    /// Mask the API key for display (first 4 + last 4 chars).
    pub fn masked(&self) -> Self {
        let mut copy = self.clone();
        copy.api_key = copy.api_key.map(|k| mask_key(&k));
        copy
    }

    /// If this config's `api_key` is a masked sentinel (returned by `masked()`),
    /// replace it with the real key from `stored`. Used by PUT/PATCH handlers so
    /// that clients can round-trip settings without corrupting the stored key.
    pub fn unmask_with(&self, stored: &LlmModelConfig) -> Self {
        let mut copy = self.clone();
        if let Some(ref key) = copy.api_key {
            if is_masked_key(key) {
                copy.api_key = stored.api_key.clone();
            }
        }
        copy
    }
}

impl From<&LLMProvider> for LlmModelConfig {
    fn from(provider: &LLMProvider) -> Self {
        match provider {
            LLMProvider::OpenAI { api_key, model } => Self {
                provider: "openai".into(),
                api_key: Some(api_key.clone()),
                model: Some(model.clone()),
                base_url: None,
                region: None,
                options: LlmOptions::default(),
            },
            LLMProvider::Anthropic { api_key, model } => Self {
                provider: "anthropic".into(),
                api_key: Some(api_key.clone()),
                model: Some(model.clone()),
                base_url: None,
                region: None,
                options: LlmOptions::default(),
            },
            LLMProvider::Gemini { api_key, model } => Self {
                provider: "gemini".into(),
                api_key: Some(api_key.clone()),
                model: Some(model.clone()),
                base_url: None,
                region: None,
                options: LlmOptions::default(),
            },
            LLMProvider::Glm { api_key, model } => Self {
                provider: "glm".into(),
                api_key: Some(api_key.clone()),
                model: Some(model.clone()),
                base_url: None,
                region: None,
                options: LlmOptions::default(),
            },
            LLMProvider::Kimi { api_key, model } => Self {
                provider: "kimi".into(),
                api_key: Some(api_key.clone()),
                model: Some(model.clone()),
                base_url: None,
                region: None,
                options: LlmOptions::default(),
            },
            LLMProvider::Ollama { base_url, model } => Self {
                provider: "ollama".into(),
                api_key: None,
                model: Some(model.clone()),
                base_url: Some(base_url.clone()),
                region: None,
                options: LlmOptions::default(),
            },
            LLMProvider::Vertex {
                base_url,
                api_key,
                model,
            } => Self {
                provider: "vertex".into(),
                api_key: Some(api_key.clone()),
                model: Some(model.clone()),
                base_url: Some(base_url.clone()),
                region: None,
                options: LlmOptions::default(),
            },
            LLMProvider::Bedrock { region, model } => Self {
                provider: "bedrock".into(),
                api_key: None,
                model: Some(model.clone()),
                base_url: None,
                region: Some(region.clone()),
                options: LlmOptions::default(),
            },
            LLMProvider::Gateway {
                base_url,
                api_key,
                model,
            } => Self {
                provider: "gateway".into(),
                api_key: Some(api_key.clone()),
                model: Some(model.clone()),
                base_url: Some(base_url.clone()),
                region: None,
                options: LlmOptions::default(),
            },
        }
    }
}

/// Top-level LLM settings with separate ingestion and retrieval configs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmSettings {
    /// Model used for ingestion (summarization)
    pub ingestion: LlmModelConfig,
    /// Model used for retrieval (search reasoning)
    pub retrieval: LlmModelConfig,
}

impl LlmSettings {
    /// Create settings that use the same provider for both ingestion and retrieval.
    pub fn from_single(provider: &LLMProvider) -> Self {
        let config = LlmModelConfig::from(provider);
        Self {
            ingestion: config.clone(),
            retrieval: config,
        }
    }

    /// Return a copy with API keys masked for display.
    pub fn masked(&self) -> Self {
        Self {
            ingestion: self.ingestion.masked(),
            retrieval: self.retrieval.masked(),
        }
    }
}

fn mask_key(key: &str) -> String {
    if key.len() <= 8 {
        "****".to_string()
    } else {
        format!("{}...{}", &key[..4], &key[key.len() - 4..])
    }
}

/// Returns `true` when `key` looks like a value produced by `mask_key`.
///
/// Masked keys are either `"****"` (short keys) or exactly 11 characters in
/// the form `"xxxx...xxxx"` (4 chars + literal `...` + 4 chars).
pub fn is_masked_key(key: &str) -> bool {
    key == "****" || (key.len() == 11 && key.is_char_boundary(4) && &key[4..7] == "...")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_round_trip_openai() {
        let provider = LLMProvider::openai("sk-test-key");
        let config = LlmModelConfig::from(&provider);
        assert_eq!(config.provider, "openai");
        assert_eq!(config.api_key.as_deref(), Some("sk-test-key"));
        assert_eq!(
            config.model.as_deref(),
            Some(super::super::defaults::OPENAI)
        );

        let back = config.to_provider().unwrap();
        assert_eq!(back.provider_name(), "openai");
        assert_eq!(back.model(), super::super::defaults::OPENAI);
    }

    #[test]
    fn test_default_model_when_none() {
        let config = LlmModelConfig {
            provider: "openai".into(),
            api_key: Some("sk-test".into()),
            model: None,
            base_url: None,
            region: None,
            options: LlmOptions::default(),
        };
        let p = config.to_provider().unwrap();
        assert_eq!(p.model(), super::super::defaults::OPENAI);
    }

    #[test]
    fn test_round_trip_gateway() {
        let provider = LLMProvider::gateway("gw-key");
        let config = LlmModelConfig::from(&provider);
        assert_eq!(config.provider, "gateway");
        assert_eq!(
            config.base_url.as_deref(),
            Some(super::super::defaults::GATEWAY_BASE_URL)
        );
        let back = config.to_provider().unwrap();
        assert_eq!(back.provider_name(), "gateway");
        assert_eq!(back.model(), super::super::defaults::GATEWAY);
    }

    #[test]
    fn test_round_trip_ollama() {
        let provider = LLMProvider::ollama("llama3.3");
        let config = LlmModelConfig::from(&provider);
        assert_eq!(config.provider, "ollama");
        assert!(config.api_key.is_none());
        assert_eq!(
            config.base_url.as_deref(),
            Some("http://localhost:11434/v1")
        );

        let back = config.to_provider().unwrap();
        assert_eq!(back.provider_name(), "ollama");
    }

    #[test]
    fn test_round_trip_vertex() {
        let provider = LLMProvider::vertex(
            "https://us-central1-aiplatform.googleapis.com/v1/projects/p/locations/us-central1/endpoints/openapi",
            "test-token",
            super::super::defaults::VERTEX,
        );
        let config = LlmModelConfig::from(&provider);
        assert_eq!(config.provider, "vertex");
        assert_eq!(config.api_key.as_deref(), Some("test-token"));
        assert_eq!(
            config.model.as_deref(),
            Some(super::super::defaults::VERTEX)
        );
        assert!(config
            .base_url
            .as_deref()
            .unwrap()
            .contains("aiplatform.googleapis.com"));

        let back = config.to_provider().unwrap();
        assert_eq!(back.provider_name(), "vertex");
        assert_eq!(back.model(), super::super::defaults::VERTEX);
    }

    #[test]
    fn test_round_trip_bedrock() {
        let provider = LLMProvider::bedrock("us-east-1", super::super::defaults::BEDROCK);
        let config = LlmModelConfig::from(&provider);
        assert_eq!(config.provider, "bedrock");
        assert!(config.api_key.is_none());
        assert_eq!(config.region.as_deref(), Some("us-east-1"));
        assert_eq!(
            config.model.as_deref(),
            Some(super::super::defaults::BEDROCK)
        );

        // to_provider needs region (from config or AWS_REGION); set it in config
        let back = config.to_provider().unwrap();
        assert_eq!(back.provider_name(), "bedrock");
        assert_eq!(back.model(), super::super::defaults::BEDROCK);
    }

    #[test]
    fn test_mask_key() {
        assert_eq!(mask_key("sk-1234567890abcdef"), "sk-1...cdef");
        assert_eq!(mask_key("short"), "****");
    }

    #[test]
    fn test_unknown_provider_error() {
        let config = LlmModelConfig {
            provider: "unknown".into(),
            api_key: None,
            model: None,
            base_url: None,
            region: None,
            options: LlmOptions::default(),
        };
        assert!(config.to_provider().is_err());
    }

    #[test]
    fn test_settings_from_single() {
        let provider = LLMProvider::openai_mini("sk-test");
        let settings = LlmSettings::from_single(&provider);
        assert_eq!(settings.ingestion.provider, "openai");
        assert_eq!(settings.retrieval.provider, "openai");
    }

    #[test]
    fn test_options_default() {
        let opts = LlmOptions::default();
        assert!(opts.temperature.is_none());
        assert!(opts.max_tokens.is_none());
        assert!(!opts.disable_thinking);
    }
}
