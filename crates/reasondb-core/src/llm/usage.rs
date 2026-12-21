//! Token usage and optional USD cost estimation for LLM calls.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Token counts for a single LLM call (or an aggregate).
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenUsage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl TokenUsage {
    pub fn new(input_tokens: u64, output_tokens: u64) -> Self {
        Self {
            input_tokens,
            output_tokens,
        }
    }

    pub fn total(&self) -> u64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }

    pub fn saturating_add(&self, other: TokenUsage) -> Self {
        Self {
            input_tokens: self.input_tokens.saturating_add(other.input_tokens),
            output_tokens: self.output_tokens.saturating_add(other.output_tokens),
        }
    }
}

impl From<&rig::completion::Usage> for TokenUsage {
    fn from(u: &rig::completion::Usage) -> Self {
        Self {
            input_tokens: u.input_tokens.unwrap_or(0),
            output_tokens: u.output_tokens.unwrap_or(0),
        }
    }
}

/// Phase / kind label for metrics and traces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LlmCallKind {
    Complete,
    Extract,
    Rank,
    Verify,
    BatchVerify,
    Summarize,
    Chunk,
    Decompose,
    /// Vercel AI Gateway Decisions API (`POST /v1/decisions`).
    Decision,
    Other,
}

impl LlmCallKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Complete => "complete",
            Self::Extract => "extract",
            Self::Rank => "rank",
            Self::Verify => "verify",
            Self::BatchVerify => "batch_verify",
            Self::Summarize => "summarize",
            Self::Chunk => "chunk",
            Self::Decompose => "decompose",
            Self::Decision => "decision",
            Self::Other => "other",
        }
    }
}

/// One recorded LLM call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmCallRecord {
    pub provider: String,
    pub model: String,
    pub kind: LlmCallKind,
    /// High-level phase for metrics (`ingest` / `query` / `other`).
    pub phase: String,
    pub usage: TokenUsage,
    pub duration_secs: f64,
    /// Optional USD estimate for this call.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
}

/// Aggregated usage for a job or query.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LlmUsageAggregate {
    pub calls: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub estimated_cost_usd: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<LlmCallRecord>,
}

impl LlmUsageAggregate {
    pub fn record(&mut self, rec: LlmCallRecord) {
        self.calls = self.calls.saturating_add(1);
        self.input_tokens = self.input_tokens.saturating_add(rec.usage.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(rec.usage.output_tokens);
        if let Some(c) = rec.estimated_cost_usd {
            self.estimated_cost_usd = Some(self.estimated_cost_usd.unwrap_or(0.0) + c);
        }
        self.records.push(rec);
    }

    pub fn token_usage(&self) -> TokenUsage {
        TokenUsage::new(self.input_tokens, self.output_tokens)
    }
}

/// Price per 1M tokens for a model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelPrice {
    pub input_per_million: f64,
    pub output_per_million: f64,
}

impl ModelPrice {
    pub const fn new(input_per_million: f64, output_per_million: f64) -> Self {
        Self {
            input_per_million,
            output_per_million,
        }
    }

    pub fn estimate(&self, usage: TokenUsage) -> f64 {
        (usage.input_tokens as f64) * self.input_per_million / 1_000_000.0
            + (usage.output_tokens as f64) * self.output_per_million / 1_000_000.0
    }
}

/// Configurable price table keyed by `"provider/model"` or bare `model`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PriceTable {
    pub prices: HashMap<String, ModelPrice>,
}

impl PriceTable {
    /// Built-in approximate list prices (USD / 1M tokens) for current defaults.
    /// Override via config; never treated as billing truth.
    pub fn with_builtin_defaults() -> Self {
        let mut prices = HashMap::new();
        let insert = |m: &mut HashMap<String, ModelPrice>, key: &str, inp: f64, out: f64| {
            m.insert(key.to_string(), ModelPrice::new(inp, out));
        };
        // OpenAI GPT-6 Luna
        insert(&mut prices, "gpt-6-luna", 0.10, 0.50);
        insert(&mut prices, "openai/gpt-6-luna", 0.10, 0.50);
        insert(&mut prices, "openai/gpt-4o", 2.50, 10.00);
        insert(&mut prices, "gpt-4o", 2.50, 10.00);
        // Anthropic
        insert(&mut prices, "claude-sonnet-5-5", 2.00, 10.00);
        insert(&mut prices, "claude-haiku-5-5", 0.10, 0.50);
        insert(&mut prices, "anthropic.claude-haiku-5-5", 0.10, 0.50);
        insert(&mut prices, "anthropic.claude-sonnet-5-5", 2.00, 10.00);
        // Gemini
        insert(&mut prices, "gemini-3.5-flash-lite", 0.10, 0.40);
        insert(&mut prices, "gemini-3.8-flash", 0.30, 2.50);
        // GLM (free tier listed as 0)
        insert(&mut prices, "glm-4.7-flash", 0.0, 0.0);
        insert(&mut prices, "glm-5.3-flash", 0.12, 0.42);
        // Kimi — approximate; override in config for accuracy
        insert(&mut prices, "kimi-k3", 0.60, 2.50);
        insert(&mut prices, "kimi-k3.1-pro", 1.00, 4.00);
        // Gateway Decisions models (input-priced; decisions emit ~0 output tokens)
        insert(&mut prices, "typesafe-ai/jev-1.14.0", 0.042, 0.0);
        insert(&mut prices, "jev-1.14.0", 0.042, 0.0);
        insert(&mut prices, "openai/gpt-6-luna-decisions", 0.10, 0.0);
        insert(&mut prices, "gpt-6-luna-decisions", 0.10, 0.0);
        // Flat per-request models: encoded as $0.001 per 1 "input token" unit
        // (DecisionsClient records TokenUsage::new(1, 0) for these).
        insert(&mut prices, "parallel/parallel-decisions-fast", 1000.0, 0.0);
        insert(&mut prices, "parallel-decisions-fast", 1000.0, 0.0);
        Self { prices }
    }

    pub fn estimate(&self, provider: &str, model: &str, usage: TokenUsage) -> Option<f64> {
        let keys = [
            format!("{provider}/{model}"),
            model.to_string(),
            // Gateway ids already look like openai/gpt-6-luna
            model.to_string(),
        ];
        for key in &keys {
            if let Some(p) = self.prices.get(key) {
                return Some(p.estimate(usage));
            }
        }
        None
    }
}

/// Callback invoked after each recorded LLM call (e.g. Prometheus export).
pub type UsageSink = Arc<dyn Fn(&LlmCallRecord) + Send + Sync>;

/// Shared accumulator used by Reasoner / DynamicReasoner.
#[derive(Clone, Default)]
pub struct UsageTracker {
    inner: Arc<Mutex<LlmUsageAggregate>>,
    prices: Arc<Mutex<PriceTable>>,
    /// Optional sink invoked after each call (e.g. Prometheus).
    sink: Arc<Mutex<Option<UsageSink>>>,
    phase: Arc<Mutex<String>>,
}

impl UsageTracker {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(LlmUsageAggregate::default())),
            prices: Arc::new(Mutex::new(PriceTable::with_builtin_defaults())),
            sink: Arc::new(Mutex::new(None)),
            phase: Arc::new(Mutex::new("other".into())),
        }
    }

    pub fn with_prices(self, prices: PriceTable) -> Self {
        if let Ok(mut p) = self.prices.lock() {
            *p = prices;
        }
        self
    }

    pub fn set_prices(&self, prices: PriceTable) {
        if let Ok(mut p) = self.prices.lock() {
            *p = prices;
        }
    }

    pub fn set_phase(&self, phase: impl Into<String>) {
        if let Ok(mut p) = self.phase.lock() {
            *p = phase.into();
        }
    }

    pub fn set_sink<F>(&self, sink: F)
    where
        F: Fn(&LlmCallRecord) + Send + Sync + 'static,
    {
        if let Ok(mut s) = self.sink.lock() {
            *s = Some(Arc::new(sink) as UsageSink);
        }
    }

    pub fn set_sink_arc(&self, sink: Option<UsageSink>) {
        if let Ok(mut s) = self.sink.lock() {
            *s = sink;
        }
    }

    pub fn record(
        &self,
        provider: &str,
        model: &str,
        kind: LlmCallKind,
        usage: TokenUsage,
        duration_secs: f64,
    ) {
        let phase = self
            .phase
            .lock()
            .map(|p| p.clone())
            .unwrap_or_else(|_| "other".into());
        let estimated_cost_usd = self
            .prices
            .lock()
            .ok()
            .and_then(|p| p.estimate(provider, model, usage));
        let rec = LlmCallRecord {
            provider: provider.to_string(),
            model: model.to_string(),
            kind,
            phase,
            usage,
            duration_secs,
            estimated_cost_usd,
        };
        if let Ok(sink) = self.sink.lock() {
            if let Some(cb) = sink.as_ref() {
                cb(&rec);
            }
        }
        if let Ok(mut agg) = self.inner.lock() {
            agg.record(rec);
        }
    }

    pub fn snapshot(&self) -> LlmUsageAggregate {
        self.inner.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn reset(&self) {
        if let Ok(mut g) = self.inner.lock() {
            *g = LlmUsageAggregate::default();
        }
    }
}

/// Parse OpenAI-compatible `usage` objects (including Vercel AI Gateway).
///
/// Accepts both modern (`input_tokens` / `output_tokens`) and Chat Completions
/// (`prompt_tokens` / `completion_tokens`) field names.
pub fn parse_openai_compatible_usage(usage: &serde_json::Value) -> TokenUsage {
    let input = usage
        .get("input_tokens")
        .or_else(|| usage.get("prompt_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    let output = usage
        .get("output_tokens")
        .or_else(|| usage.get("completion_tokens"))
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    TokenUsage::new(input, output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_gateway_and_chat_completions_usage() {
        let gateway = serde_json::json!({"input_tokens": 10, "output_tokens": 4});
        assert_eq!(
            parse_openai_compatible_usage(&gateway),
            TokenUsage::new(10, 4)
        );

        let chat =
            serde_json::json!({"prompt_tokens": 12, "completion_tokens": 3, "total_tokens": 15});
        assert_eq!(parse_openai_compatible_usage(&chat), TokenUsage::new(12, 3));
    }

    #[test]
    fn price_table_estimates_luna() {
        let table = PriceTable::with_builtin_defaults();
        let cost = table
            .estimate(
                "openai",
                "gpt-6-luna",
                TokenUsage::new(1_000_000, 1_000_000),
            )
            .unwrap();
        assert!((cost - 0.60).abs() < 1e-9);
    }

    #[test]
    fn tracker_aggregates_and_notifies_sink() {
        let tracker = UsageTracker::new();
        let hits = Arc::new(Mutex::new(0u64));
        let hits2 = hits.clone();
        tracker.set_sink(move |_| {
            *hits2.lock().unwrap() += 1;
        });
        tracker.set_phase("query");
        tracker.record(
            "openai",
            "gpt-6-luna",
            LlmCallKind::Verify,
            TokenUsage::new(100, 20),
            0.05,
        );
        let snap = tracker.snapshot();
        assert_eq!(snap.calls, 1);
        assert_eq!(snap.input_tokens, 100);
        assert_eq!(snap.output_tokens, 20);
        assert!(snap.estimated_cost_usd.is_some());
        assert_eq!(*hits.lock().unwrap(), 1);
        assert_eq!(snap.records[0].phase, "query");
    }
}
