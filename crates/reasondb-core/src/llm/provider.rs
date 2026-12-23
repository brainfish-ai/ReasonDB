//! Multi-provider LLM implementation
//!
//! This module provides a unified interface to multiple LLM providers:
//! - OpenAI (GPT-6 Luna, etc.)
//! - Anthropic (Claude Sonnet / Haiku 5.5, etc.)
//! - Google Gemini
//! - GLM (Zhipu AI)
//! - Kimi (Moonshot AI)
//! - Ollama (local models — Llama, Qwen, Mistral, etc.)
//! - Google Vertex AI (Gemini via OpenAI-compatible endpoint)
//! - AWS Bedrock (Claude, etc. via Converse API)
//! - Vercel AI Gateway (OpenAI-compatible multi-provider proxy)
//!
//! Uses rig-core 0.47 `CompletionRequest` + `Model::call` with optional
//! `output_schema` (schemars) for structured JSON extraction.
//! Default model IDs live in [`super::defaults`].

use std::time::Instant;

use async_trait::async_trait;
use reqwest::Client as ReqwestClient;
use rig::completion::CompletionRequest;
use rig::providers::anthropic::Anthropic;
use rig::providers::openai::{OpenAI, OpenAIConfig};
use serde::Serialize;
use tracing::{debug, error, info, warn};

use super::defaults::{self, GATEWAY_BASE_URL};
use super::usage::{parse_openai_compatible_usage, LlmCallKind, TokenUsage, UsageTracker};
use super::{
    BatchSummaryResult, ChunkGroup, ChunkGroupResult, DecomposedQueryResult, DocumentRanking,
    DocumentRankings, DocumentSummary, DomainVocabResult, GapAliasesItem, GapAliasesResult,
    GapQuestionsItem, GapQuestionsResult, NodeSummary, ReasoningConfig, ReasoningEngine,
    SummarizationContext, TraversalDecision, TraversalDecisions, VerificationResult,
    VerificationResultRaw,
};
use crate::error::{ReasonError, Result};
use crate::query_decomposer::{DomainContext, SubQuery};

/// Extract valid JSON from an LLM response that may contain markdown fences or prose.
/// Tries (in order): raw parse, fence-stripped parse, brace/bracket extraction.
fn extract_json_from_response(response: &str) -> &str {
    let trimmed = response.trim();

    // Fast path: response is already valid-looking JSON
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return trimmed;
    }

    // Strip markdown code fences: ```json ... ``` (possibly with trailing prose)
    if let Some(after_fence) = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
    {
        if let Some(end) = after_fence.find("```") {
            return after_fence[..end].trim();
        }
    }

    // Last resort: find the first { or [ and its matching close
    if let Some(start) = trimmed.find('{') {
        if let Some(end) = trimmed.rfind('}') {
            if end > start {
                return &trimmed[start..=end];
            }
        }
    }
    if let Some(start) = trimmed.find('[') {
        if let Some(end) = trimmed.rfind(']') {
            if end > start {
                return &trimmed[start..=end];
            }
        }
    }

    trimmed
}

/// Extract plain text from a Bedrock Converse response output (assistant message content).
#[cfg(feature = "bedrock")]
fn extract_bedrock_message_text(
    output: Option<&aws_sdk_bedrockruntime::types::ConverseOutput>,
) -> Result<String> {
    use aws_sdk_bedrockruntime::types::ContentBlock;
    let output =
        output.ok_or_else(|| ReasonError::Reasoning("Bedrock returned no output".into()))?;
    let msg = output
        .as_message()
        .map_err(|_| ReasonError::Reasoning("Bedrock output was not a message".into()))?;
    let text: String = msg
        .content()
        .iter()
        .filter_map(|block| {
            if let ContentBlock::Text(s) = block {
                Some(s.clone())
            } else {
                None
            }
        })
        .collect();
    if text.is_empty() {
        return Err(ReasonError::Reasoning(
            "Bedrock response contained no text content".into(),
        ));
    }
    Ok(text)
}

/// Attempt to repair malformed JSON where the LLM flattened multiple array
/// elements into a single object with duplicate keys.
///
/// Pattern detected:
/// `{"selections": [{"node_id":"a","confidence":0.9,"reasoning":"x","node_id":"b",...}]}`
///
/// Repaired to:
/// `{"selections": [{"node_id":"a","confidence":0.9,"reasoning":"x"},{"node_id":"b",...}]}`
fn repair_duplicate_key_json(json_str: &str, duplicate_field: &str) -> Option<String> {
    use regex::Regex;

    let pattern = format!(r#",\s*"{}"\s*:"#, regex::escape(duplicate_field));
    let split_re = Regex::new(&pattern).ok()?;

    let first_field_pattern = format!(r#""{}"\s*:"#, regex::escape(duplicate_field));
    let first_re = Regex::new(&first_field_pattern).ok()?;

    let all_matches: Vec<_> = first_re.find_iter(json_str).collect();
    if all_matches.len() < 2 {
        return None;
    }

    let repaired = split_re.replacen(
        json_str,
        all_matches.len() - 1,
        &format!(r#"}},{{"{}":"#, duplicate_field),
    );

    if serde_json::from_str::<serde_json::Value>(&repaired).is_ok() {
        debug!(
            "Repaired duplicate-key JSON for field '{}'",
            duplicate_field
        );
        Some(repaired.into_owned())
    } else {
        None
    }
}

/// Supported LLM providers
#[derive(Debug, Clone)]
pub enum LLMProvider {
    /// OpenAI GPT models
    OpenAI { api_key: String, model: String },
    /// Anthropic Claude models
    Anthropic { api_key: String, model: String },
    /// Google Gemini models
    Gemini { api_key: String, model: String },
    /// Zhipu AI GLM models (OpenAI-compatible API)
    Glm { api_key: String, model: String },
    /// Moonshot AI Kimi models (OpenAI-compatible API)
    Kimi { api_key: String, model: String },
    /// Ollama local models (OpenAI-compatible API, no API key needed)
    Ollama { base_url: String, model: String },
    /// Google Vertex AI (Gemini via OpenAI-compatible endpoint)
    Vertex {
        base_url: String,
        api_key: String,
        model: String,
    },
    /// AWS Bedrock (Converse API; uses default credential chain)
    Bedrock { region: String, model: String },
    /// Vercel AI Gateway (OpenAI-compatible; model ids like `openai/gpt-6-luna`)
    Gateway {
        base_url: String,
        api_key: String,
        model: String,
    },
}

impl LLMProvider {
    /// Create an OpenAI provider with the cheap capable default (`gpt-6-luna`).
    pub fn openai_mini(api_key: impl Into<String>) -> Self {
        Self::OpenAI {
            api_key: api_key.into(),
            model: defaults::OPENAI.to_string(),
        }
    }

    /// Create an OpenAI provider with the default model.
    pub fn openai(api_key: impl Into<String>) -> Self {
        Self::OpenAI {
            api_key: api_key.into(),
            model: defaults::OPENAI.to_string(),
        }
    }

    /// Create an Anthropic provider with Claude Sonnet 5.5.
    pub fn claude_sonnet(api_key: impl Into<String>) -> Self {
        Self::Anthropic {
            api_key: api_key.into(),
            model: defaults::ANTHROPIC.to_string(),
        }
    }

    /// Create an Anthropic provider with Claude Haiku 5.5 (fast, cost-effective).
    pub fn claude_haiku(api_key: impl Into<String>) -> Self {
        Self::Anthropic {
            api_key: api_key.into(),
            model: defaults::ANTHROPIC_HAIKU.to_string(),
        }
    }

    /// Create an Anthropic provider with a custom model name
    pub fn anthropic_custom(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::Anthropic {
            api_key: api_key.into(),
            model: model.into(),
        }
    }

    /// Create a Gemini provider with the current cheap Flash default.
    pub fn gemini(api_key: impl Into<String>) -> Self {
        Self::Gemini {
            api_key: api_key.into(),
            model: defaults::GEMINI.to_string(),
        }
    }

    /// Create a Gemini provider with a stronger Flash/pro-tier default.
    pub fn gemini_pro(api_key: impl Into<String>) -> Self {
        Self::Gemini {
            api_key: api_key.into(),
            model: defaults::GEMINI_PRO.to_string(),
        }
    }

    /// Create a GLM provider with the current cheap Flash default.
    pub fn glm(api_key: impl Into<String>) -> Self {
        Self::Glm {
            api_key: api_key.into(),
            model: defaults::GLM.to_string(),
        }
    }

    /// Create a GLM provider with a stronger Flash default.
    pub fn glm_plus(api_key: impl Into<String>) -> Self {
        Self::Glm {
            api_key: api_key.into(),
            model: defaults::GLM_PLUS.to_string(),
        }
    }

    /// Create a Kimi provider with the current default.
    pub fn kimi(api_key: impl Into<String>) -> Self {
        Self::Kimi {
            api_key: api_key.into(),
            model: defaults::KIMI.to_string(),
        }
    }

    /// Create a Kimi provider with the long-context / flagship helper default.
    pub fn kimi_long(api_key: impl Into<String>) -> Self {
        Self::Kimi {
            api_key: api_key.into(),
            model: defaults::KIMI_LONG.to_string(),
        }
    }

    /// Create a Vercel AI Gateway provider (reads nothing from env; pass the key).
    pub fn gateway(api_key: impl Into<String>) -> Self {
        Self::Gateway {
            base_url: GATEWAY_BASE_URL.to_string(),
            api_key: api_key.into(),
            model: defaults::GATEWAY.to_string(),
        }
    }

    /// Create a Vercel AI Gateway provider with a custom model id (e.g. `openai/gpt-4o`).
    pub fn gateway_model(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self::Gateway {
            base_url: GATEWAY_BASE_URL.to_string(),
            api_key: api_key.into(),
            model: model.into(),
        }
    }

    /// Create an Ollama provider with the default local endpoint
    pub fn ollama(model: impl Into<String>) -> Self {
        Self::Ollama {
            base_url: "http://localhost:11434/v1".to_string(),
            model: model.into(),
        }
    }

    /// Create an Ollama provider with a custom base URL
    pub fn ollama_from_url(base_url: impl Into<String>, model: impl Into<String>) -> Self {
        Self::Ollama {
            base_url: base_url.into(),
            model: model.into(),
        }
    }

    /// Create a Vertex AI provider (base_url = Vertex openapi endpoint, api_key = Google Cloud token)
    pub fn vertex(
        base_url: impl Into<String>,
        api_key: impl Into<String>,
        model: impl Into<String>,
    ) -> Self {
        Self::Vertex {
            base_url: base_url.into(),
            api_key: api_key.into(),
            model: model.into(),
        }
    }

    /// Create an AWS Bedrock provider (uses default credential chain)
    pub fn bedrock(region: impl Into<String>, model: impl Into<String>) -> Self {
        Self::Bedrock {
            region: region.into(),
            model: model.into(),
        }
    }

    /// The provider name (e.g. "openai", "anthropic")
    pub fn provider_name(&self) -> &str {
        match self {
            Self::OpenAI { .. } => "openai",
            Self::Anthropic { .. } => "anthropic",
            Self::Gemini { .. } => "gemini",
            Self::Glm { .. } => "glm",
            Self::Kimi { .. } => "kimi",
            Self::Ollama { .. } => "ollama",
            Self::Vertex { .. } => "vertex",
            Self::Bedrock { .. } => "bedrock",
            Self::Gateway { .. } => "gateway",
        }
    }

    /// The model identifier (e.g. "gpt-6-luna", "claude-sonnet-5-5")
    pub fn model(&self) -> &str {
        match self {
            Self::OpenAI { model, .. }
            | Self::Anthropic { model, .. }
            | Self::Gemini { model, .. }
            | Self::Glm { model, .. }
            | Self::Kimi { model, .. }
            | Self::Ollama { model, .. }
            | Self::Vertex { model, .. }
            | Self::Bedrock { model, .. }
            | Self::Gateway { model, .. } => model,
        }
    }
}

/// Multi-provider reasoning engine.
///
/// Supports structured output extraction via `schemars::JsonSchema`.
///
/// # Example
///
/// ```rust,ignore
/// use reasondb_core::llm::{Reasoner, LLMProvider};
///
/// // Using OpenAI
/// let reasoner = Reasoner::new(LLMProvider::openai_mini("sk-..."));
///
/// // Using Claude
/// let reasoner = Reasoner::new(LLMProvider::claude_sonnet("sk-ant-..."));
///
/// // Using Gemini
/// let reasoner = Reasoner::new(LLMProvider::gemini("your-api-key"));
/// ```
#[derive(Clone)]
pub struct Reasoner {
    provider: LLMProvider,
    config: ReasoningConfig,
    options: super::config::LlmOptions,
    usage: UsageTracker,
}

impl Reasoner {
    /// Create a new Reasoner with the specified provider
    pub fn new(provider: LLMProvider) -> Self {
        Self {
            provider,
            config: ReasoningConfig::default(),
            options: super::config::LlmOptions::default(),
            usage: UsageTracker::new(),
        }
    }

    /// Set custom configuration
    pub fn with_config(mut self, config: ReasoningConfig) -> Self {
        self.config = config;
        self
    }

    /// Set LLM options (temperature, max_tokens, etc.)
    pub fn with_options(mut self, options: super::config::LlmOptions) -> Self {
        self.options = options;
        self
    }

    /// Shared usage tracker (tokens / optional cost).
    pub fn usage_tracker(&self) -> &UsageTracker {
        &self.usage
    }

    /// Replace the usage tracker (e.g. to share one across ingestion + retrieval).
    pub fn with_usage_tracker(mut self, usage: UsageTracker) -> Self {
        self.usage = usage;
        self
    }

    fn record_usage(&self, kind: LlmCallKind, usage: TokenUsage, duration_secs: f64) {
        self.usage.record(
            self.provider.provider_name(),
            self.provider.model(),
            kind,
            usage,
            duration_secs,
        );
    }

    /// Build `additional_params` JSON from options (top_p, penalties).
    fn additional_params_json(&self) -> Option<serde_json::Value> {
        let mut map = serde_json::Map::new();
        if let Some(top_p) = self.options.top_p {
            map.insert("top_p".into(), serde_json::json!(top_p));
        }
        if let Some(fp) = self.options.frequency_penalty {
            map.insert("frequency_penalty".into(), serde_json::json!(fp));
        }
        if let Some(pp) = self.options.presence_penalty {
            map.insert("presence_penalty".into(), serde_json::json!(pp));
        }
        if map.is_empty() {
            None
        } else {
            Some(serde_json::Value::Object(map))
        }
    }

    /// Get the effective preamble: options override, or fallback to the provided default.
    fn effective_preamble<'a>(&'a self, default: &'a str) -> &'a str {
        self.options.system_prompt.as_deref().unwrap_or(default)
    }

    /// Get effective max_tokens (options override or given default).
    fn effective_max_tokens(&self, default: u64) -> u64 {
        self.options.max_tokens.unwrap_or(default)
    }

    /// Get effective temperature as f64.
    fn effective_temperature(&self) -> Option<f64> {
        self.options.temperature.map(|t| t as f64)
    }

    /// Format candidates for the prompt
    fn format_candidates(&self, candidates: &[NodeSummary]) -> String {
        candidates
            .iter()
            .enumerate()
            .map(|(i, c)| {
                format!(
                    "{}. ID: \"{}\" | Title: \"{}\" | Summary: {}",
                    i + 1,
                    c.id,
                    c.title,
                    c.summary
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Like `extract` but caps output to `max_tokens` — used for compact
    /// scoring tasks where verbose reasoning preamble must be suppressed.
    async fn extract_compact<T>(&self, prompt: &str, max_tokens: u64) -> Result<T>
    where
        T: serde::de::DeserializeOwned + schemars::JsonSchema + Serialize + Send + Sync + 'static,
    {
        // Temporarily override max_tokens via a cloned reasoner options.
        let mut opts_override = self.options.clone();
        opts_override.max_tokens = Some(max_tokens);
        let overridden = Reasoner {
            provider: self.provider.clone(),
            config: self.config.clone(),
            options: opts_override,
            usage: self.usage.clone(),
        };
        overridden.extract::<T>(prompt).await
    }

    /// Execute a completion request and extract structured output
    async fn extract<T>(&self, prompt: &str) -> Result<T>
    where
        T: serde::de::DeserializeOwned + schemars::JsonSchema + Serialize + Send + Sync + 'static,
    {
        info!(
            provider = self.provider.provider_name(),
            model = self.provider.model(),
            "LLM extraction request"
        );

        let schema = schemars::schema_for!(T);
        let default_preamble =
            "You are a JSON extraction assistant. Always respond with valid JSON only, no other text.";

        match &self.provider {
            LLMProvider::OpenAI { api_key, model } => {
                let client = OpenAI::new(api_key);
                let req = self.completion_request(prompt, default_preamble, 4096, Some(schema));
                let text = self
                    .call_chat_text(
                        &client,
                        model,
                        req,
                        "OpenAI extraction",
                        LlmCallKind::Extract,
                    )
                    .await?;
                Self::parse_structured_json(&text)
            }
            LLMProvider::Anthropic { api_key, model } => {
                // Keep schema-in-prompt + repair for Anthropic reliability; also
                // attach output_schema when the wire supports it.
                let client = Anthropic::new(api_key);
                let schema_json = serde_json::to_string_pretty(&schema)
                    .map_err(|e| ReasonError::Reasoning(format!("Schema error: {e}")))?;
                let extraction_prompt = format!(
                    "Extract the following information and return ONLY valid JSON matching this schema.\n\
                    IMPORTANT: When the schema has an array of objects, return EACH item as a SEPARATE object in the array.\n\n\
                    Schema:\n{schema_json}\n\nText:\n{prompt}"
                );
                let req = self.completion_request(
                    &extraction_prompt,
                    default_preamble,
                    4096,
                    Some(schema),
                );
                let response = self
                    .call_anthropic_text(&client, model, req, LlmCallKind::Extract)
                    .await?;
                debug!(
                    response_len = response.len(),
                    "Anthropic raw response (first 500 chars): {}",
                    response.chars().take(500).collect::<String>()
                );
                Self::parse_structured_json(&response)
            }
            LLMProvider::Gemini { api_key, model } => {
                // Direct HTTP: responseMimeType + schema-in-prompt (rig Gemini
                // structured output paths have historically been fragile).
                let schema_json = serde_json::to_string_pretty(&schema)
                    .map_err(|e| ReasonError::Reasoning(format!("Schema error: {e}")))?;

                let preamble = self
                    .options
                    .system_prompt
                    .as_deref()
                    .unwrap_or(default_preamble);

                let extraction_prompt = format!(
                    "Extract the following information and return ONLY valid JSON matching this schema.\n\
                    IMPORTANT: When the schema has an array of objects, return EACH item as a SEPARATE object in the array.\n\n\
                    Schema:\n{schema_json}\n\nText:\n{prompt}"
                );

                // thinkingBudget: 0 disables the thinking phase on gemini-2.5-flash.
                let request_body = serde_json::json!({
                    "contents": [{
                        "parts": [{"text": extraction_prompt}],
                        "role": "user"
                    }],
                    "systemInstruction": {
                        "parts": [{"text": preamble}],
                        "role": "user"
                    },
                    "generationConfig": {
                        "responseMimeType": "application/json",
                        "maxOutputTokens": self.effective_max_tokens(8192),
                        "thinkingConfig": {
                            "thinkingBudget": 0
                        }
                    }
                });

                let http_client = ReqwestClient::new();
                let response = http_client
                    .post(format!(
                        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
                    ))
                    .json(&request_body)
                    .send()
                    .await
                    .map_err(|e| ReasonError::Reasoning(format!("Gemini HTTP error: {e}")))?;

                if !response.status().is_success() {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    return Err(ReasonError::Reasoning(format!(
                        "Gemini extraction error: HTTP {status}: {body}"
                    )));
                }

                let response_json: serde_json::Value = response.json().await.map_err(|e| {
                    ReasonError::Reasoning(format!("Gemini response parse error: {e}"))
                })?;

                let finish_reason = response_json["candidates"][0]["finishReason"]
                    .as_str()
                    .unwrap_or("unknown");
                let prompt_tokens = response_json["usageMetadata"]["promptTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                let candidates_tokens = response_json["usageMetadata"]["candidatesTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                let thoughts_tokens = response_json["usageMetadata"]["thoughtsTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                let total_tokens = response_json["usageMetadata"]["totalTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                info!(
                    finish_reason,
                    prompt_tokens,
                    candidates_tokens,
                    thoughts_tokens,
                    total_tokens,
                    "Gemini extraction response"
                );
                self.record_usage(
                    LlmCallKind::Extract,
                    TokenUsage::new(prompt_tokens, candidates_tokens),
                    0.0,
                );
                if finish_reason == "MAX_TOKENS" {
                    warn!(
                        prompt_tokens,
                        candidates_tokens,
                        thoughts_tokens,
                        max_output_tokens = self.effective_max_tokens(8192),
                        "Gemini hit MAX_TOKENS — response will be truncated"
                    );
                }

                let text = response_json["candidates"][0]["content"]["parts"][0]["text"]
                    .as_str()
                    .ok_or_else(|| {
                        ReasonError::Reasoning(format!(
                            "No text in Gemini response: {}",
                            response_json
                                .to_string()
                                .chars()
                                .take(500)
                                .collect::<String>()
                        ))
                    })?;

                Self::parse_structured_json(text)
            }
            LLMProvider::Glm { api_key, model } => {
                let client =
                    Self::openai_compatible_client(api_key, "https://open.bigmodel.cn/api/paas/v4");
                let req = self.completion_request(prompt, default_preamble, 4096, Some(schema));
                let text = self
                    .call_chat_text(&client, model, req, "GLM extraction", LlmCallKind::Extract)
                    .await?;
                Self::parse_structured_json(&text)
            }
            LLMProvider::Kimi { api_key, model } => {
                let client = Self::openai_compatible_client(api_key, "https://api.moonshot.ai/v1");
                let kimi_preamble = "You are a structured data extraction assistant. Extract the requested information accurately.";
                let req = self.completion_request(prompt, kimi_preamble, 4096, Some(schema));
                let text = self
                    .call_chat_text(&client, model, req, "Kimi extraction", LlmCallKind::Extract)
                    .await?;
                Self::parse_structured_json(&text)
            }
            LLMProvider::Ollama { base_url, model } => {
                let client = Self::openai_compatible_client("ollama", base_url);
                let req = self.completion_request(prompt, default_preamble, 4096, Some(schema));
                let text = self
                    .call_chat_text(
                        &client,
                        model,
                        req,
                        "Ollama extraction",
                        LlmCallKind::Extract,
                    )
                    .await?;
                Self::parse_structured_json(&text)
            }
            LLMProvider::Vertex {
                base_url,
                api_key,
                model,
            } => {
                let client = Self::openai_compatible_client(api_key, base_url);
                let req = self.completion_request(prompt, default_preamble, 4096, Some(schema));
                let text = self
                    .call_chat_text(
                        &client,
                        model,
                        req,
                        "Vertex extraction",
                        LlmCallKind::Extract,
                    )
                    .await?;
                Self::parse_structured_json(&text)
            }

            LLMProvider::Gateway {
                base_url,
                api_key,
                model,
            } => {
                let client = Self::openai_compatible_client(api_key, base_url);
                let req = self.completion_request(prompt, default_preamble, 4096, Some(schema));
                let text = self
                    .call_chat_text(
                        &client,
                        model,
                        req,
                        "Gateway extraction",
                        LlmCallKind::Extract,
                    )
                    .await?;
                Self::parse_structured_json(&text)
            }
            #[cfg(feature = "bedrock")]
            LLMProvider::Bedrock { region, model } => {
                let config = aws_config::defaults(aws_config::BehaviorVersion::latest())
                    .region(aws_sdk_bedrockruntime::config::Region::new(region.clone()))
                    .load()
                    .await;
                let client = aws_sdk_bedrockruntime::Client::new(&config);
                let system = vec![aws_sdk_bedrockruntime::types::SystemContentBlock::Text(
                    self.effective_preamble(default_preamble).to_string(),
                )];
                let schema_json = serde_json::to_string_pretty(&schema)
                    .map_err(|e| ReasonError::Reasoning(format!("Schema error: {e}")))?;
                let extraction_prompt = format!(
                    "Extract the following information and return ONLY valid JSON matching this schema.\n\
                    IMPORTANT: When the schema has an array of objects, return EACH item as a SEPARATE object in the array.\n\n\
                    Schema:\n{schema_json}\n\nText:\n{prompt}"
                );
                let user_message = aws_sdk_bedrockruntime::types::Message::builder()
                    .role(aws_sdk_bedrockruntime::types::ConversationRole::User)
                    .content(aws_sdk_bedrockruntime::types::ContentBlock::Text(
                        extraction_prompt,
                    ))
                    .build();
                let inference_config =
                    aws_sdk_bedrockruntime::types::InferenceConfiguration::builder()
                        .max_tokens(self.effective_max_tokens(4096) as i32)
                        .build();
                let response = client
                    .converse()
                    .model_id(model)
                    .set_messages(Some(vec![user_message]))
                    .set_system(Some(system))
                    .set_inference_config(Some(inference_config))
                    .send()
                    .await
                    .map_err(|e| {
                        error!("Bedrock Converse failed: {e}");
                        ReasonError::Reasoning(format!("Bedrock extraction error: {e}"))
                    })?;
                let response_text = extract_bedrock_message_text(response.output())?;
                Self::parse_structured_json(&response_text)
            }
            #[cfg(not(feature = "bedrock"))]
            LLMProvider::Bedrock { .. } => Err(ReasonError::Reasoning(
                "AWS Bedrock support is not compiled in. Rebuild with --features bedrock.".into(),
            )),
        }
    }

    /// Fast extraction for ranking: lower max_tokens, terse preamble.
    /// Keeps all other provider options but overrides token budget and system prompt.
    async fn extract_lean<T>(&self, prompt: &str) -> Result<T>
    where
        T: serde::de::DeserializeOwned + schemars::JsonSchema + Serialize + Send + Sync + 'static,
    {
        let mut lean = self.clone();
        lean.options.max_tokens = Some(1024);
        lean.options.system_prompt = Some("Return ONLY valid JSON. No explanation.".into());
        lean.extract(prompt).await
    }

    /// Build a rig `CompletionRequest` from current LLM options.
    fn completion_request(
        &self,
        prompt: &str,
        default_preamble: &str,
        default_max_tokens: u64,
        schema: Option<schemars::Schema>,
    ) -> CompletionRequest {
        let mut req = CompletionRequest::new(prompt.to_string())
            .preamble(self.effective_preamble(default_preamble))
            .max_tokens(Some(self.effective_max_tokens(default_max_tokens)));
        if let Some(temp) = self.effective_temperature() {
            req = req.temperature(Some(temp));
        }
        if let Some(params) = self.additional_params_json() {
            req = req.additional_params(Some(params));
        }
        if let Some(schema) = schema {
            req = req.output_schema(Some(schema));
        }
        req
    }

    /// OpenAI-compatible client at an arbitrary base URL.
    fn openai_compatible_client(api_key: &str, base_url: &str) -> OpenAI {
        OpenAIConfig::new(api_key).with_base_url(base_url).client()
    }

    /// Call a chat-completions model and return concatenated assistant text.
    async fn call_chat_text(
        &self,
        client: &OpenAI,
        model: &str,
        req: CompletionRequest,
        label: &str,
        kind: LlmCallKind,
    ) -> Result<String> {
        let started = Instant::now();
        let response = client
            .chat(model)
            .call(req)
            .await
            .map_err(|e| ReasonError::Reasoning(format!("{label} error: {e}")))?;
        let mut usage = TokenUsage::from(&response.usage);
        // Prefer raw OpenAI/Gateway usage when present (covers both field names).
        if let Some(raw_usage) = response.raw.get("usage") {
            let parsed = parse_openai_compatible_usage(raw_usage);
            if parsed.total() > 0 {
                usage = parsed;
            }
        }
        self.record_usage(kind, usage, started.elapsed().as_secs_f64());
        Ok(response.text())
    }

    /// Call Anthropic Messages and return concatenated assistant text.
    async fn call_anthropic_text(
        &self,
        client: &Anthropic,
        model: &str,
        req: CompletionRequest,
        kind: LlmCallKind,
    ) -> Result<String> {
        let started = Instant::now();
        let response = client.completion(model).call(req).await.map_err(|e| {
            error!("Anthropic API call failed: {e}");
            ReasonError::Reasoning(format!("Anthropic error: {e}"))
        })?;
        self.record_usage(
            kind,
            TokenUsage::from(&response.usage),
            started.elapsed().as_secs_f64(),
        );
        Ok(response.text())
    }

    /// Parse JSON (with markdown/fence stripping + duplicate-key repair) into T.
    fn parse_structured_json<T>(response: &str) -> Result<T>
    where
        T: serde::de::DeserializeOwned,
    {
        let json_str = extract_json_from_response(response);
        match serde_json::from_str(json_str) {
            Ok(parsed) => Ok(parsed),
            Err(e) => {
                let err_msg = e.to_string();
                if err_msg.contains("duplicate field") {
                    let field = err_msg
                        .strip_prefix("duplicate field `")
                        .and_then(|s| s.split('`').next())
                        .unwrap_or("node_id");
                    if let Some(repaired) = repair_duplicate_key_json(json_str, field) {
                        if let Ok(parsed) = serde_json::from_str(&repaired) {
                            warn!(
                                "LLM returned duplicate-key JSON (field '{field}'), repaired successfully"
                            );
                            return Ok(parsed);
                        }
                    }
                }
                Err(ReasonError::Reasoning(format!(
                    "Failed to parse JSON response: {e}. Response was: {}",
                    json_str.chars().take(500).collect::<String>()
                )))
            }
        }
    }

    /// Execute a simple completion (for summarization)
    async fn complete(&self, prompt: &str) -> Result<String> {
        info!(
            provider = self.provider.provider_name(),
            model = self.provider.model(),
            "LLM completion request"
        );
        let default_preamble = "You are a helpful assistant.";
        match &self.provider {
            LLMProvider::OpenAI { api_key, model } => {
                let client = OpenAI::new(api_key);
                let req = self.completion_request(prompt, default_preamble, 4096, None);
                self.call_chat_text(
                    &client,
                    model,
                    req,
                    "OpenAI completion",
                    LlmCallKind::Complete,
                )
                .await
            }
            LLMProvider::Anthropic { api_key, model } => {
                let client = Anthropic::new(api_key);
                let req = self.completion_request(prompt, default_preamble, 4096, None);
                self.call_anthropic_text(&client, model, req, LlmCallKind::Complete)
                    .await
            }
            LLMProvider::Gemini { api_key, model } => {
                let preamble = self
                    .options
                    .system_prompt
                    .as_deref()
                    .unwrap_or(default_preamble);

                let mut generation_config = serde_json::json!({
                    "maxOutputTokens": self.effective_max_tokens(4096),
                    "thinkingConfig": { "thinkingBudget": 0 }
                });
                if let Some(temp) = self.effective_temperature() {
                    generation_config["temperature"] = serde_json::json!(temp);
                }

                let request_body = serde_json::json!({
                    "contents": [{ "parts": [{"text": prompt}], "role": "user" }],
                    "systemInstruction": { "parts": [{"text": preamble}], "role": "user" },
                    "generationConfig": generation_config
                });

                let http_client = ReqwestClient::new();
                let response = http_client
                    .post(format!(
                        "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent?key={api_key}"
                    ))
                    .json(&request_body)
                    .send()
                    .await
                    .map_err(|e| ReasonError::Reasoning(format!("Gemini HTTP error: {e}")))?;

                if !response.status().is_success() {
                    let status = response.status();
                    let body = response.text().await.unwrap_or_default();
                    return Err(ReasonError::Reasoning(format!(
                        "Gemini completion error: HTTP {status} — {body}"
                    )));
                }

                let response_json: serde_json::Value = response.json().await.map_err(|e| {
                    ReasonError::Reasoning(format!("Gemini response parse error: {e}"))
                })?;

                let finish_reason = response_json["candidates"][0]["finishReason"]
                    .as_str()
                    .unwrap_or("unknown");
                let prompt_tokens = response_json["usageMetadata"]["promptTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                let candidates_tokens = response_json["usageMetadata"]["candidatesTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                let thoughts_tokens = response_json["usageMetadata"]["thoughtsTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                let total_tokens = response_json["usageMetadata"]["totalTokenCount"]
                    .as_u64()
                    .unwrap_or(0);
                info!(
                    finish_reason,
                    prompt_tokens,
                    candidates_tokens,
                    thoughts_tokens,
                    total_tokens,
                    "Gemini completion response"
                );
                self.record_usage(
                    LlmCallKind::Complete,
                    TokenUsage::new(prompt_tokens, candidates_tokens),
                    0.0,
                );
                if finish_reason == "MAX_TOKENS" {
                    warn!(
                        prompt_tokens,
                        candidates_tokens,
                        thoughts_tokens,
                        max_output_tokens = self.effective_max_tokens(4096),
                        "Gemini hit MAX_TOKENS — completion response will be truncated"
                    );
                }

                response_json["candidates"][0]["content"]["parts"][0]["text"]
                    .as_str()
                    .ok_or_else(|| {
                        ReasonError::Reasoning(format!(
                            "No text in Gemini completion response: {}",
                            response_json
                                .to_string()
                                .chars()
                                .take(500)
                                .collect::<String>()
                        ))
                    })
                    .map(|s| s.to_string())
            }
            LLMProvider::Glm { api_key, model } => {
                let client =
                    Self::openai_compatible_client(api_key, "https://open.bigmodel.cn/api/paas/v4");
                let req = self.completion_request(prompt, default_preamble, 4096, None);
                self.call_chat_text(&client, model, req, "GLM completion", LlmCallKind::Complete)
                    .await
            }
            LLMProvider::Kimi { api_key, model } => {
                let client = Self::openai_compatible_client(api_key, "https://api.moonshot.ai/v1");
                let req = self.completion_request(prompt, default_preamble, 4096, None);
                self.call_chat_text(
                    &client,
                    model,
                    req,
                    "Kimi completion",
                    LlmCallKind::Complete,
                )
                .await
            }
            LLMProvider::Ollama { base_url, model } => {
                let client = Self::openai_compatible_client("ollama", base_url);
                let req = self.completion_request(prompt, default_preamble, 4096, None);
                self.call_chat_text(
                    &client,
                    model,
                    req,
                    "Ollama completion",
                    LlmCallKind::Complete,
                )
                .await
            }
            LLMProvider::Vertex {
                base_url,
                api_key,
                model,
            } => {
                let client = Self::openai_compatible_client(api_key, base_url);
                let req = self.completion_request(prompt, default_preamble, 4096, None);
                self.call_chat_text(
                    &client,
                    model,
                    req,
                    "Vertex completion",
                    LlmCallKind::Complete,
                )
                .await
            }

            LLMProvider::Gateway {
                base_url,
                api_key,
                model,
            } => {
                let client = Self::openai_compatible_client(api_key, base_url);
                let req = self.completion_request(prompt, default_preamble, 4096, None);
                self.call_chat_text(
                    &client,
                    model,
                    req,
                    "Gateway completion",
                    LlmCallKind::Complete,
                )
                .await
            }
            #[cfg(feature = "bedrock")]
            LLMProvider::Bedrock { region, model } => {
                let config = aws_config::defaults(aws_config::BehaviorVersion::latest())
                    .region(aws_sdk_bedrockruntime::config::Region::new(region.clone()))
                    .load()
                    .await;
                let client = aws_sdk_bedrockruntime::Client::new(&config);
                let user_message = aws_sdk_bedrockruntime::types::Message::builder()
                    .role(aws_sdk_bedrockruntime::types::ConversationRole::User)
                    .content(aws_sdk_bedrockruntime::types::ContentBlock::Text(
                        prompt.to_string(),
                    ))
                    .build();
                let inference_config =
                    aws_sdk_bedrockruntime::types::InferenceConfiguration::builder()
                        .max_tokens(self.effective_max_tokens(4096) as i32)
                        .build();
                let response = client
                    .converse()
                    .model_id(model)
                    .set_messages(Some(vec![user_message]))
                    .set_inference_config(Some(inference_config))
                    .send()
                    .await
                    .map_err(|e| {
                        error!("Bedrock Converse failed: {e}");
                        ReasonError::Reasoning(format!("Bedrock completion error: {e}"))
                    })?;
                extract_bedrock_message_text(response.output())
            }
            #[cfg(not(feature = "bedrock"))]
            LLMProvider::Bedrock { .. } => Err(ReasonError::Reasoning(
                "AWS Bedrock support is not compiled in. Rebuild with --features bedrock.".into(),
            )),
        }
    }
}

#[async_trait]
impl ReasoningEngine for Reasoner {
    async fn decide_next_step(
        &self,
        query: &str,
        current_context: &str,
        candidates: &[NodeSummary],
        max_selections: usize,
    ) -> Result<Vec<TraversalDecision>> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }

        let context_part = if current_context.is_empty() {
            String::new()
        } else {
            format!("\nCurrent location: {}\n", current_context)
        };

        let prompt = format!(
            r#"You are a document navigation assistant. Select sections that directly address the user's query.

Query: "{}"
{}
Available sections:
{}

Select up to {} sections most likely to contain a direct answer.
- A section that merely mentions a query keyword in a footnote or unrelated context is NOT worth exploring.
- For queries comparing multiple entities (e.g. "Compare Apple, Tesla, and Microsoft"): sections covering the queried metrics for ANY ONE of those entities are highly worth exploring — include them.
- Only skip a section if its summary clearly shows it is about something entirely different from the query topic.

Return JSON with this EXACT structure (each selection is a SEPARATE object in the array):
{{"selections": [{{"node_id": "exact_id_from_list", "confidence": 0.9, "reasoning": "revenue data FY2023"}}, {{"node_id": "another_id", "confidence": 0.7, "reasoning": "disability benefit rules"}}]}}

"reasoning" MUST be 3-6 words only — e.g. "revenue figures FY2023" or "disability benefit waiting period".

If none seem relevant, return: {{"selections": []}}"#,
            query,
            context_part,
            self.format_candidates(candidates),
            max_selections
        );

        debug!("Deciding next step with {} candidates", candidates.len());

        let result: TraversalDecisions = self.extract(&prompt).await?;

        Ok(result.selections)
    }

    async fn verify_answer(&self, query: &str, content: &str) -> Result<VerificationResult> {
        // Truncate content if too long
        let truncated_content: String = content.chars().take(4000).collect();

        let prompt = format!(
            r#"Does this content directly answer or provide substantive information needed to answer the user's query?

Query: "{}"

Content:
{}

Rules:
- is_relevant: true if the content directly answers the query OR provides key information needed to answer any part of it
- For queries comparing multiple entities (e.g. "Compare Apple, Tesla, and Microsoft revenue"): content about ONE of those entities is highly relevant if it covers the queried metric for that entity — mark is_relevant: true
- A section that merely mentions a query keyword in passing (e.g. a Docker command in a monitoring setup guide when the query is about Docker support) is NOT relevant — set is_relevant: false
- is_sufficient: true ONLY when the content alone is enough to answer the query without retrieving more sections (Sufficient Context). Use false when the content is on-topic but incomplete, or when key conditions/exceptions are missing.
- relevance_score: rate on an INTEGER scale from 1 to 10. Each level is distinct — choose carefully:
   10 = comprehensive, self-contained answer covering all aspects of the query
    9 = directly and completely answers the query with minor gaps
    8 = strong answer with clear, actionable information, or fully covers one entity in a multi-entity comparison
    7 = good answer but missing some context, or covers most of one entity's data in a comparison
    6 = partially answers — provides useful info but leaves key questions open
    5 = related content that gives helpful context without answering directly
    4 = mentions the topic but doesn't provide a useful answer
    3 = only loosely related, mostly about something else
    2 = barely related — superficial keyword overlap only
    1 = not relevant at all"#,
            query, truncated_content
        );

        debug!("Verifying relevance for query: {}", query);

        let raw: VerificationResultRaw = self.extract(&prompt).await?;

        Ok(raw.into())
    }

    async fn batch_verify_answers(
        &self,
        query: &str,
        candidates: &[crate::llm::BatchVerifyInput],
    ) -> Result<Vec<VerificationResult>> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        // Single-item — reuse the well-tuned single verify_answer prompt
        // to avoid spending tokens on batch scaffolding.
        if candidates.len() == 1 {
            return Ok(vec![
                self.verify_answer(query, &candidates[0].content).await?,
            ]);
        }

        // Build a compact section list; cap each entry at 120 chars to keep
        // the total prompt small — the content is just a summary hint and
        // doesn't need to be complete for relevance scoring.
        let sections: String = candidates
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let snippet: String = c.content.chars().take(1500).collect();
                format!("[{}] {}", i, snippet)
            })
            .collect::<Vec<_>>()
            .join("\n");

        // Sparse-output format: only return sections with score >= 5 (moderate
        // relevance). Score 5 means "contains relevant info", 7+ means "directly
        // answers". Using 5 prevents false-negative misses on clause-embedded
        // topics (e.g. hazardous activity exclusions, cancellation provisions).
        let prompt = format!(
            r#"Score sections for relevance to the query. Return JSON only.

Query: "{}"

Sections:
{}

Return ONLY sections with score >= 5:
{{"relevant": [{{"index": 0, "score": 8}}, {{"index": 3, "score": 5}}]}}

Rules:
- score: INTEGER 1-10 (10 = perfectly on-topic, 1 = completely unrelated)
- Only list sections where score >= 5
- Sections not listed are treated as irrelevant (score < 5)
- Return empty array if nothing scores >= 5: {{"relevant": []}}"#,
            query, sections,
        );

        debug!(
            "Batch-verifying {} candidates (sparse output) for query: {}",
            candidates.len(),
            query
        );

        // Use compact mode (max 768 tokens) to prevent verbose reasoning text
        // before the JSON — with threshold=5 more entries appear, ~30 tokens each.
        let batch: crate::llm::BatchVerifyResponse = self.extract_compact(&prompt, 768).await?;

        // Sparse response: unlisted = not relevant (confidence = 0).
        let mut out = vec![
            VerificationResult {
                is_relevant: false,
                confidence: 0.0,
                is_sufficient: Some(false),
            };
            candidates.len()
        ];
        for score in batch.relevant {
            if score.index < out.len() {
                let raw = VerificationResultRaw {
                    is_relevant: score.score >= 5,
                    relevance_score: score.score,
                    // Score ≥ 8 ⇒ clearly sufficient on the shared rubric.
                    is_sufficient: Some(score.score >= 8),
                };
                out[score.index] = raw.into();
            }
        }
        Ok(out)
    }

    async fn summarize(&self, content: &str, context: &SummarizationContext) -> Result<String> {
        let truncated_content: String = content.chars().take(8000).collect();

        let title_hint = context
            .title
            .as_ref()
            .map(|t| format!("Section title: \"{}\"\n", t))
            .unwrap_or_default();

        let node_type = if context.is_leaf {
            "content"
        } else {
            "section summaries"
        };

        let aliases_enabled =
            crate::reason_config::ReasonRetrievalConfig::from_env().ingest_aliases;
        let aliases_hint = if aliases_enabled {
            "\n- Also weave in common alternative phrasings / lay synonyms for domain terms (e.g. hazardous activity for occupation/sport/pastime exclusions) so keyword search can match either wording"
        } else {
            ""
        };

        let prompt = format!(
            r#"{}Summarize this {} in 1-2 sentences. Focus on:
- What topics/concepts are covered
- Key facts, figures, or conclusions
- What questions this section could answer{}

{}

Provide only the summary, no additional commentary."#,
            title_hint, node_type, aliases_hint, truncated_content
        );

        debug!("Summarizing content ({} chars)", content.len());

        self.complete(&prompt).await
    }

    async fn summarize_batch(
        &self,
        items: &[(String, String, SummarizationContext)],
    ) -> Result<Vec<(String, String)>> {
        if items.is_empty() {
            return Ok(Vec::new());
        }

        // For a single item, fall back to the regular summarize path
        if items.len() == 1 {
            let (id, content, ctx) = &items[0];
            let summary = self.summarize(content, ctx).await?;
            return Ok(vec![(id.clone(), summary)]);
        }

        info!(
            provider = self.provider.provider_name(),
            model = self.provider.model(),
            batch_size = items.len(),
            "LLM batch summarization request"
        );

        let nodes_formatted: String = items
            .iter()
            .map(|(node_id, content, ctx)| {
                let truncated: String = content.chars().take(2000).collect();
                let node_type = if ctx.is_leaf {
                    "content"
                } else {
                    "section summaries"
                };
                let title = ctx.title.as_deref().unwrap_or("Untitled");
                format!(
                    "[node_id: \"{}\"] Title: \"{}\" ({})\n{}",
                    node_id, title, node_type, truncated
                )
            })
            .collect::<Vec<_>>()
            .join("\n---\n");

        let aliases_enabled =
            crate::reason_config::ReasonRetrievalConfig::from_env().ingest_aliases;
        let aliases_fields = if aliases_enabled {
            r#"
- "aliases": 2-6 short alternative phrasings / lay synonyms for concepts in the section (e.g. "dangerous activity", "extreme sport", "hazardous occupation"). Use [] if none apply."#
        } else {
            ""
        };

        let prompt = format!(
            r#"Summarize each of the following sections in 1-2 sentences. For each section, focus on:
- What topics/concepts are covered
- Key facts, figures, or conclusions
- What questions this section could answer

Sections to summarize:
{nodes_formatted}

Return a JSON object with a "summaries" array. Each element must have:
- "node_id": the exact node_id from the section header
- "summary": a 1-2 sentence summary{aliases_fields}

Return summaries for ALL {count} sections."#,
            count = items.len()
        );

        debug!("Batch summarizing {} nodes", items.len());

        let result: BatchSummaryResult = self.extract(&prompt).await?;

        Ok(result
            .summaries
            .into_iter()
            .map(|item| (item.node_id, item.summary))
            .collect())
    }

    async fn summarize_batch_with_refs(
        &self,
        items: &[(String, String, SummarizationContext)],
    ) -> Result<Vec<(String, crate::llm::SummaryWithMeta)>> {
        if items.is_empty() {
            return Ok(Vec::new());
        }

        if items.len() == 1 {
            let (id, content, ctx) = &items[0];
            let summary = self.summarize(content, ctx).await?;
            return Ok(vec![(
                id.clone(),
                crate::llm::SummaryWithMeta {
                    summary,
                    references: vec![],
                    aliases: vec![],
                },
            )]);
        }

        info!(
            provider = self.provider.provider_name(),
            model = self.provider.model(),
            batch_size = items.len(),
            "LLM batch summarize+cross-ref request"
        );

        let nodes_formatted: String = items
            .iter()
            .map(|(node_id, content, ctx)| {
                let truncated: String = content.chars().take(2000).collect();
                let node_type = if ctx.is_leaf {
                    "content"
                } else {
                    "section summaries"
                };
                let title = ctx.title.as_deref().unwrap_or("Untitled");
                format!(
                    "[node_id: \"{}\"] Title: \"{}\" ({})\n{}",
                    node_id, title, node_type, truncated
                )
            })
            .collect::<Vec<_>>()
            .join("\n---\n");

        let aliases_enabled =
            crate::reason_config::ReasonRetrievalConfig::from_env().ingest_aliases;
        let aliases_fields = if aliases_enabled {
            r#"
- "aliases": 2-6 short alternative phrasings / lay synonyms for concepts in the section
  (e.g. "dangerous activity", "extreme sport", "hazardous occupation", "cancel cover").
  Prefer everyday wording a user might search with. Use [] if none apply."#
        } else {
            ""
        };

        let prompt = format!(
            r#"Summarize each section and identify any explicit cross-references to other sections.

Sections:
{nodes_formatted}

Return a JSON object with a "summaries" array. Each element must have:
- "node_id": the exact node_id from the section header
- "summary": a 1-2 sentence summary covering topics, key facts, and what questions it answers
- "references": list of verbatim cross-reference strings as they appear in the text
  (e.g. "Section 10.2", "the Exclusions section", "Chapter 5", "Appendix A").
  Copy the text EXACTLY as it appears. Use [] if no explicit references found.{aliases_fields}

Only include EXPLICIT textual references (e.g. "see Section X", "refer to the Definitions clause") —
NOT general topic overlaps. Return [] when a section has no such references.

Return summaries for ALL {count} sections."#,
            count = items.len()
        );

        let result: BatchSummaryResult = self.extract(&prompt).await?;

        Ok(result
            .summaries
            .into_iter()
            .map(|item| {
                (
                    item.node_id,
                    crate::llm::SummaryWithMeta {
                        summary: item.summary,
                        references: item.references,
                        aliases: item.aliases,
                    },
                )
            })
            .collect())
    }

    async fn rank_documents(
        &self,
        query: &str,
        documents: &[DocumentSummary],
        top_k: usize,
    ) -> Result<Vec<DocumentRanking>> {
        if documents.is_empty() {
            return Ok(Vec::new());
        }

        const MAX_SUMMARY_CHARS: usize = 120;
        const MAX_SNIPPET_CHARS: usize = 80;
        const MAX_SECTIONS: usize = 3;

        let docs_formatted: String = documents
            .iter()
            .enumerate()
            .map(|(i, doc)| {
                let summary: &str = if doc.summary.len() > MAX_SUMMARY_CHARS {
                    &doc.summary[..MAX_SUMMARY_CHARS]
                } else {
                    &doc.summary
                };
                let mut entry = format!("{}. [{}] \"{}\" - {}", i + 1, doc.id, doc.title, summary);
                if !doc.matched_sections.is_empty() {
                    let sections: Vec<&str> = doc
                        .matched_sections
                        .iter()
                        .take(MAX_SECTIONS)
                        .map(|s| s.as_str())
                        .collect();
                    entry.push_str(&format!(" | sections: {}", sections.join(", ")));
                }
                if let Some(ref snippet) = doc.best_snippet {
                    let snip: &str = if snippet.len() > MAX_SNIPPET_CHARS {
                        &snippet[..MAX_SNIPPET_CHARS]
                    } else {
                        snippet
                    };
                    entry.push_str(&format!(" | match: {}", snip));
                }
                entry
            })
            .collect::<Vec<_>>()
            .join("\n");

        let prompt = format!(
            r#"Rank documents by relevance to the query. Return ONLY JSON.

Query: "{}"

Documents:
{}

Return top {} relevant docs (relevance > 0.3), highest first.
Format: {{"rankings": [{{"document_id": "...", "relevance": 0.9}}]}}"#,
            query, docs_formatted, top_k
        );

        debug!("Ranking {} documents for query: {}", documents.len(), query);

        let result: DocumentRankings = self.extract_lean(&prompt).await?;

        let mut rankings = result.rankings;
        rankings.sort_by(|a, b| {
            b.relevance
                .partial_cmp(&a.relevance)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        rankings.truncate(top_k);

        Ok(rankings)
    }

    async fn decompose_query(
        &self,
        query: &str,
        domain_context: Option<&DomainContext>,
    ) -> Result<Vec<SubQuery>> {
        let description_line = domain_context
            .and_then(|ctx| ctx.description.as_ref())
            .map(|d| format!("Collection description: {}\n", d))
            .unwrap_or_default();

        let vocab_line = domain_context
            .filter(|ctx| !ctx.vocab_hints.is_empty())
            .map(|ctx| {
                format!(
                    "Known domain terms (use these when appropriate): {}\n",
                    ctx.vocab_hints.join(", ")
                )
            })
            .unwrap_or_default();

        let table_name_line = domain_context
            .map(|ctx| format!("Document collection: \"{}\"\n", ctx.table_name))
            .unwrap_or_default();

        let context_hints_line = domain_context
            .filter(|ctx| !ctx.context_hints.is_empty())
            .map(|ctx| {
                let entries: Vec<String> = ctx
                    .context_hints
                    .iter()
                    .map(|(k, v)| format!("{}: {}", k, v))
                    .collect();
                format!("Domain context: {}\n", entries.join(", "))
            })
            .unwrap_or_default();

        let prompt = format!(
            r#"You are a search query expert. A user is searching a document collection and may not know the domain-specific terminology used in the documents.

{table_name_line}{description_line}{context_hints_line}{vocab_line}
User query: "{query}"

Decide if a single domain-aware reformulation would improve recall:
- If the query already uses precise domain terminology that maps directly to document content, return an EMPTY array — no reformulation needed.
- If the query uses natural language or general terms that may not match technical document vocabulary, return exactly ONE alternative phrasing that uses domain-specific terminology.

The original query is always searched separately. Your job is to provide at most one complementary reformulation that covers what the original would miss.

Return JSON:
{{"sub_queries": [{{"text": "reformulated query", "rationale": "what gap this covers"}}]}}

Return an empty array if no reformulation is needed: {{"sub_queries": []}}"#,
        );

        debug!("Decomposing query: {}", query);

        let result: DecomposedQueryResult = self.extract(&prompt).await.unwrap_or_else(|e| {
            tracing::warn!("Query decomposition failed, no reformulation added: {}", e);
            DecomposedQueryResult {
                sub_queries: vec![],
            }
        });

        Ok(result
            .sub_queries
            .into_iter()
            .map(|item| SubQuery {
                text: item.text,
                rationale: item.rationale,
            })
            .collect())
    }

    async fn extract_domain_vocab(
        &self,
        document_summary: &str,
        existing_vocab: &[String],
    ) -> Result<Vec<String>> {
        let truncated: String = document_summary.chars().take(3000).collect();

        let existing_line = if existing_vocab.is_empty() {
            String::new()
        } else {
            format!(
                "\nAlready known terms (do NOT include these): {}\n",
                existing_vocab.join(", ")
            )
        };

        let prompt = format!(
            r#"Extract domain-specific technical terms and jargon from this document summary.

Focus on:
- Technical product names and abbreviations (e.g. "TPD", "IBR", "PDS")
- Domain-specific concepts a general user would not know to search for
- Policy or procedural terms used by domain experts
- Acronyms and their full forms

Document summary:
{truncated}{existing_line}

Return up to 15 new unique terms. Return an empty array if the summary contains no domain-specific terminology.

Return JSON:
{{"terms": ["term1", "term2", ...]}}"#,
        );

        debug!("Extracting domain vocab from document summary");

        let result: DomainVocabResult = self.extract(&prompt).await.unwrap_or_else(|e| {
            tracing::warn!("Domain vocab extraction failed: {}", e);
            DomainVocabResult { terms: vec![] }
        });

        Ok(result.terms)
    }

    async fn generate_gap_questions(
        &self,
        sections: &[(String, String, String)],
        questions_per_node: usize,
    ) -> Result<Vec<GapQuestionsItem>> {
        if sections.is_empty() {
            return Ok(vec![]);
        }

        let n = questions_per_node.max(1);
        let mut section_blocks = String::new();
        for (node_id, title, body) in sections {
            let truncated: String = body.chars().take(2000).collect();
            section_blocks.push_str(&format!(
                "\n---\nnode_id: {node_id}\ntitle: {title}\ntext:\n{truncated}\n"
            ));
        }

        let prompt = format!(
            r#"You generate realistic end-user search questions for document sections.

For EACH section below, write exactly {n} questions a non-expert user might ask.
Rules:
- Phrase questions in everyday lay language (how a customer would speak).
- Make each question specific to THIS section (names, events, limits, conditions) so it would not equally fit a sibling section.
- Do NOT copy the section's wording, jargon, or title phrases.
- Avoid generic insurance fillers alone ("what does this policy cover?", "when can I claim?").
- Do NOT invent facts outside the section; stay answerable from that section alone.
- Return one JSON object only.

Sections:{section_blocks}

Return JSON:
{{"items":[{{"node_id":"...","questions":["...","..."]}}]}}"#,
        );

        debug!(
            sections = sections.len(),
            questions_per_node = n,
            "Generating gap-mining questions"
        );

        let result: GapQuestionsResult = self.extract(&prompt).await.unwrap_or_else(|e| {
            tracing::warn!("Gap question generation failed: {}", e);
            GapQuestionsResult { items: vec![] }
        });

        Ok(result.items)
    }

    async fn generate_gap_aliases(
        &self,
        gaps: &[(String, String, String, String)],
    ) -> Result<Vec<GapAliasesItem>> {
        if gaps.is_empty() {
            return Ok(vec![]);
        }

        let mut gap_blocks = String::new();
        for (node_id, title, body, question) in gaps {
            let truncated: String = body.chars().take(1500).collect();
            gap_blocks.push_str(&format!(
                "\n---\nnode_id: {node_id}\ntitle: {title}\nuser_question: {question}\nsection_text:\n{truncated}\n"
            ));
        }

        let prompt = format!(
            r#"A keyword search failed to find the right section for each user question below.

For EACH gap, propose 1-3 short lay-term aliases that bridge the user's wording
to the section (e.g. "skydiving" / "dangerous activities" for a hazardous-pastime
exclusion). Prefer distinctive multi-word phrases taken from the user's question
that are NOT already in the section text.
Rules:
- Keep each alias a short phrase (not a sentence); max ~6 words.
- Do NOT propose generic insurance words alone (cover, policy, benefit, claim,
  excess, travel, insurance, premium) — those pollute search.
- Do NOT copy long quotes from the section.

Gaps:{gap_blocks}

Return JSON:
{{"items":[{{"node_id":"...","aliases":["...","..."]}}]}}"#,
        );

        debug!(gaps = gaps.len(), "Generating gap-bridging aliases");

        let result: GapAliasesResult = self.extract(&prompt).await.unwrap_or_else(|e| {
            tracing::warn!("Gap alias generation failed: {}", e);
            GapAliasesResult { items: vec![] }
        });

        Ok(result.items)
    }

    async fn chunk_document(
        &self,
        lines: &[String],
        window_offset: usize,
    ) -> Result<ChunkGroupResult> {
        if lines.is_empty() {
            return Ok(ChunkGroupResult { groups: vec![] });
        }

        let end_line = window_offset + lines.len() - 1;

        let numbered_lines: String = lines
            .iter()
            .enumerate()
            .map(|(i, line)| format!("{}: {}", window_offset + i, line))
            .collect::<Vec<_>>()
            .join("\n");

        let prompt = format!(
            r#"You are a document chunking assistant. Analyze the following numbered lines of text and group them into semantically coherent chunks.

Rules:
- Each chunk must cover a single topic, concept, or logical section
- Chunks must be self-contained and meaningful on their own
- Respect natural topic boundaries — do NOT split a topic across chunks
- Aim for chunks of 10–60 lines; avoid very short (< 5 lines) or very long (> 100 lines) groups
- Groups must be contiguous, non-overlapping, and together cover ALL lines from {window_offset} to {end_line}

Lines:
{numbered_lines}

Return JSON exactly:
{{"groups": [{{"start_line": 1, "end_line": 23, "heading": "Introduction"}}, ...]}}

- "start_line" and "end_line" are the EXACT line numbers shown above (1-based)
- "heading" is a short descriptive label (3–8 words) for the chunk's main topic
- Every line from {window_offset} to {end_line} must be covered exactly once"#,
        );

        debug!(
            "Agentic chunking: {} lines (offset {}–{})",
            lines.len(),
            window_offset,
            end_line
        );

        let mut result: ChunkGroupResult = self.extract(&prompt).await.unwrap_or_else(|e| {
            warn!(
                "Agentic chunking LLM call failed (falling back to single group): {}",
                e
            );
            ChunkGroupResult {
                groups: vec![ChunkGroup {
                    start_line: window_offset,
                    end_line,
                    heading: None,
                }],
            }
        });

        // Repair groups where start_line was omitted by the model (serializes as 0).
        // Groups are contiguous so start_line[i] = end_line[i-1] + 1, and start_line[0]
        // = window_offset.
        let any_missing = result.groups.iter().any(|g| g.start_line == 0);
        if any_missing {
            debug!(
                "Repairing missing start_line values in {} groups",
                result.groups.len()
            );
            let mut next_start = window_offset;
            for group in &mut result.groups {
                if group.start_line == 0 {
                    group.start_line = next_start;
                }
                next_start = group.end_line + 1;
            }
        }

        Ok(result)
    }

    fn name(&self) -> &str {
        self.provider.model()
    }

    fn usage_snapshot(&self) -> Option<super::usage::LlmUsageAggregate> {
        Some(self.usage.snapshot())
    }

    fn usage_reset(&self) {
        self.usage.reset();
    }

    fn usage_set_phase(&self, phase: &str) {
        self.usage.set_phase(phase);
    }

    fn usage_set_sink(&self, sink: Option<super::usage::UsageSink>) {
        self.usage.set_sink_arc(sink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_provider_builders() {
        let openai = LLMProvider::openai_mini("test-key");
        assert!(matches!(openai, LLMProvider::OpenAI { model, .. } if model == defaults::OPENAI));

        let claude = LLMProvider::claude_sonnet("test-key");
        assert!(
            matches!(claude, LLMProvider::Anthropic { model, .. } if model == defaults::ANTHROPIC)
        );

        let gemini = LLMProvider::gemini("test-key");
        assert!(matches!(gemini, LLMProvider::Gemini { model, .. } if model == defaults::GEMINI));

        let glm = LLMProvider::glm("test-key");
        assert!(matches!(glm, LLMProvider::Glm { ref model, .. } if model == defaults::GLM));
        assert_eq!(glm.provider_name(), "glm");

        let glm_plus = LLMProvider::glm_plus("test-key");
        assert!(matches!(glm_plus, LLMProvider::Glm { model, .. } if model == defaults::GLM_PLUS));

        let kimi = LLMProvider::kimi("test-key");
        assert!(matches!(kimi, LLMProvider::Kimi { ref model, .. } if model == defaults::KIMI));
        assert_eq!(kimi.provider_name(), "kimi");

        let kimi_long = LLMProvider::kimi_long("test-key");
        assert!(
            matches!(kimi_long, LLMProvider::Kimi { model, .. } if model == defaults::KIMI_LONG)
        );

        let ollama = LLMProvider::ollama("llama3.3");
        assert!(matches!(ollama, LLMProvider::Ollama { ref model, .. } if model == "llama3.3"));
        assert_eq!(ollama.provider_name(), "ollama");

        let ollama_custom = LLMProvider::ollama_from_url("http://remote:11434/v1", "qwen2.5");
        assert!(
            matches!(ollama_custom, LLMProvider::Ollama { base_url, model } if base_url == "http://remote:11434/v1" && model == "qwen2.5")
        );

        let vertex = LLMProvider::vertex(
            "https://us-central1-aiplatform.googleapis.com/v1/projects/p/locations/us-central1/endpoints/openapi",
            "token",
            defaults::VERTEX,
        );
        assert!(
            matches!(vertex, LLMProvider::Vertex { ref model, .. } if model == defaults::VERTEX)
        );
        assert_eq!(vertex.provider_name(), "vertex");

        let bedrock = LLMProvider::bedrock("us-east-1", defaults::BEDROCK);
        assert!(
            matches!(bedrock, LLMProvider::Bedrock { ref region, ref model, .. } if region == "us-east-1" && model == defaults::BEDROCK)
        );
        assert_eq!(bedrock.provider_name(), "bedrock");

        let gateway = LLMProvider::gateway("gw-key");
        assert!(
            matches!(gateway, LLMProvider::Gateway { ref model, .. } if model == defaults::GATEWAY)
        );
        assert_eq!(gateway.provider_name(), "gateway");
    }

    #[test]
    fn test_format_candidates() {
        let reasoner = Reasoner::new(LLMProvider::openai_mini("test"));

        let candidates = vec![
            NodeSummary {
                id: "node_1".to_string(),
                title: "Chapter 1".to_string(),
                summary: "About finance".to_string(),
                depth: 1,
                is_leaf: false,
            },
            NodeSummary {
                id: "node_2".to_string(),
                title: "Chapter 2".to_string(),
                summary: "About technology".to_string(),
                depth: 1,
                is_leaf: false,
            },
        ];

        let formatted = reasoner.format_candidates(&candidates);
        assert!(formatted.contains("node_1"));
        assert!(formatted.contains("Chapter 1"));
        assert!(formatted.contains("node_2"));
        assert!(formatted.contains("Chapter 2"));
    }

    #[test]
    fn test_repair_duplicate_key_json() {
        let malformed = r#"{"selections": [{"node_id": "aaa", "confidence": 0.95, "reasoning": "first reason", "node_id": "bbb", "confidence": 0.75, "reasoning": "second reason"}]}"#;

        let repaired =
            repair_duplicate_key_json(malformed, "node_id").expect("repair should succeed");
        let parsed: serde_json::Value =
            serde_json::from_str(&repaired).expect("repaired JSON should parse");
        let selections = parsed["selections"].as_array().unwrap();
        assert_eq!(selections.len(), 2);
        assert_eq!(selections[0]["node_id"], "aaa");
        assert_eq!(selections[1]["node_id"], "bbb");
    }

    #[test]
    fn test_repair_duplicate_reasoning_field() {
        let malformed = r#"{"selections": [{"node_id": "aaa", "confidence": 0.95, "reasoning": "first", "reasoning": "second"}]}"#;

        let repaired =
            repair_duplicate_key_json(malformed, "reasoning").expect("repair should succeed");
        let parsed: serde_json::Value =
            serde_json::from_str(&repaired).expect("repaired JSON should parse");
        let selections = parsed["selections"].as_array().unwrap();
        assert_eq!(selections.len(), 2);
    }

    #[test]
    fn test_repair_no_duplicates_returns_none() {
        let valid =
            r#"{"selections": [{"node_id": "aaa", "confidence": 0.95, "reasoning": "ok"}]}"#;
        assert!(repair_duplicate_key_json(valid, "node_id").is_none());
    }

    #[test]
    fn test_reasoner_config() {
        let config = ReasoningConfig {
            beam_width: 5,
            min_confidence: 0.5,
            ..Default::default()
        };

        let reasoner = Reasoner::new(LLMProvider::openai_mini("test")).with_config(config.clone());

        assert_eq!(reasoner.config.beam_width, 5);
        assert_eq!(reasoner.config.min_confidence, 0.5);
    }

    #[test]
    fn test_reasoner_name() {
        let openai = Reasoner::new(LLMProvider::openai_mini("test"));
        assert_eq!(openai.name(), defaults::OPENAI);

        let claude = Reasoner::new(LLMProvider::claude_sonnet("test"));
        assert!(claude.name().contains("claude"));
    }
}
