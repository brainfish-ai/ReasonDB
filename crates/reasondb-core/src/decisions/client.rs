//! HTTP client for Vercel AI Gateway Decisions (`POST {base}/decisions`).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use reqwest::Client;
use tracing::{debug, warn};

use super::cache::{decision_cache_key, DecisionCache, DecisionCacheStats};
use super::config::DecisionConfig;
use super::types::{
    DecisionAnswer, DecisionMessage, DecisionQuestion, DecisionsInput, DecisionsRequest,
    DecisionsResponse, DecisionsUsage,
};
use crate::error::{ReasonError, Result};
use crate::llm::usage::{LlmCallKind, TokenUsage, UsageTracker};

/// Shared Decisions HTTP client with caching and usage tracking.
#[derive(Clone)]
pub struct DecisionsClient {
    http: Client,
    config: Arc<DecisionConfig>,
    cache: Option<DecisionCache>,
    usage: UsageTracker,
}

impl DecisionsClient {
    pub fn from_config(config: DecisionConfig) -> Self {
        let cache = if config.cache_enabled {
            Some(DecisionCache::new(
                config.cache_size,
                config.cache_ttl_secs,
                config.cache_dir.as_ref().map(PathBuf::from),
            ))
        } else {
            None
        };
        let http = Client::builder()
            .timeout(std::time::Duration::from_millis(config.timeout_ms))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            http,
            config: Arc::new(config),
            cache,
            usage: UsageTracker::new(),
        }
    }

    pub fn config(&self) -> &DecisionConfig {
        &self.config
    }

    pub fn usage_tracker(&self) -> &UsageTracker {
        &self.usage
    }

    pub fn cache_stats(&self) -> DecisionCacheStats {
        self.cache.as_ref().map(|c| c.stats()).unwrap_or_default()
    }

    pub fn reset_cache_counters(&self) {
        if let Some(c) = &self.cache {
            c.reset_counters();
        }
    }

    /// Evaluate one or more questions against shared `input` text.
    ///
    /// Answers are returned in request order. Cache hits are merged so a
    /// partially-cached batch only asks the gateway for misses.
    pub async fn decide(
        &self,
        input: &str,
        questions: Vec<DecisionQuestion>,
    ) -> Result<Vec<DecisionAnswer>> {
        if questions.is_empty() {
            return Ok(Vec::new());
        }
        if questions.len() > 400 {
            return Err(ReasonError::Config(
                "Decisions API allows at most 400 questions per call".into(),
            ));
        }

        // Try per-question cache first.
        let mut answers: Vec<Option<DecisionAnswer>> = vec![None; questions.len()];
        let mut miss_indices: Vec<usize> = Vec::new();
        let mut miss_questions: Vec<DecisionQuestion> = Vec::new();

        for (i, q) in questions.iter().enumerate() {
            let key =
                decision_cache_key(&self.config.model, q.type_name(), q.instructions(), input);
            if let Some(cache) = &self.cache {
                if let Some(ans) = cache.get(&key) {
                    answers[i] = Some(ans);
                    continue;
                }
            }
            miss_indices.push(i);
            miss_questions.push(q.clone());
        }

        if !miss_questions.is_empty() {
            let fetched = self.call_gateway(input, miss_questions).await?;
            if fetched.len() != miss_indices.len() {
                return Err(ReasonError::Reasoning(format!(
                    "Decisions API returned {} answers for {} questions",
                    fetched.len(),
                    miss_indices.len()
                )));
            }
            for (idx, ans) in miss_indices.into_iter().zip(fetched) {
                if let Some(cache) = &self.cache {
                    let q = &questions[idx];
                    let key = decision_cache_key(
                        &self.config.model,
                        q.type_name(),
                        q.instructions(),
                        input,
                    );
                    // Do not cache refusals — they should re-trigger fallback.
                    if !ans.is_refusal() {
                        cache.insert(key, ans.clone());
                    }
                }
                answers[idx] = Some(ans);
            }
        }

        Ok(answers.into_iter().map(|a| a.expect("filled")).collect())
    }

    async fn call_gateway(
        &self,
        input: &str,
        questions: Vec<DecisionQuestion>,
    ) -> Result<Vec<DecisionAnswer>> {
        let api_key = self.config.api_key.as_ref().ok_or_else(|| {
            ReasonError::Config(
                "Decisions provider requires AI_GATEWAY_API_KEY (or VERCEL_TEAM_TOKEN / REASONDB_LLM_API_KEY)"
                    .into(),
            )
        })?;

        // Gateway Decisions only accepts role=user. Fold the stable system
        // prefix into the user message (prefix first for prompt-cache locality).
        let user = DecisionMessage {
            role: "user".into(),
            content: format!("{DECISIONS_SYSTEM_PREFIX}\n\n{input}"),
        };

        let url = format!("{}/decisions", self.config.base_url.trim_end_matches('/'));
        let body = DecisionsRequest {
            model: self.config.model.clone(),
            input: DecisionsInput::Messages(vec![user]),
            questions,
        };

        let started = Instant::now();
        debug!(
            model = %self.config.model,
            n_questions = body.questions.len(),
            "Decisions API request"
        );

        let response = self
            .http
            .post(&url)
            .bearer_auth(api_key)
            .header("Content-Type", "application/json")
            .json(&body)
            .send()
            .await
            .map_err(|e| ReasonError::Reasoning(format!("Decisions HTTP error: {e}")))?;

        let status = response.status();
        let bytes = response
            .bytes()
            .await
            .map_err(|e| ReasonError::Reasoning(format!("Decisions read error: {e}")))?;

        if !status.is_success() {
            let snippet = String::from_utf8_lossy(&bytes);
            let clipped: String = snippet.chars().take(400).collect();
            warn!(%status, body = %clipped, "Decisions API error response");
            return Err(ReasonError::Reasoning(format!(
                "Decisions API HTTP {status}: {clipped}"
            )));
        }

        let parsed: DecisionsResponse = serde_json::from_slice(&bytes)
            .map_err(|e| ReasonError::Reasoning(format!("Decisions JSON parse error: {e}")))?;

        let duration = started.elapsed().as_secs_f64();
        let usage = parsed.usage.unwrap_or_default();
        self.record_usage(&usage, duration);

        Ok(parsed.answers)
    }

    fn record_usage(&self, usage: &DecisionsUsage, duration_secs: f64) {
        let tokens = TokenUsage::new(usage.input_tokens, usage.output_tokens);
        // Per-request priced models (e.g. parallel/parallel-decisions-fast).
        if let Some(per_req) = per_request_price_usd(&self.config.model) {
            // Record tokens normally; inject cost via a custom path by
            // temporarily setting a price that yields `per_req` for this call.
            // UsageTracker estimates from the price table; for flat-rate models
            // we record zero tokens' worth and add a synthetic estimate by
            // registering a one-shot via record + manual aggregate is hard.
            // Instead: record with tokens and rely on PriceTable special-case
            // (see usage.rs). Flat-rate models use 1 "request unit" as input.
            self.usage.record(
                "gateway",
                &self.config.model,
                LlmCallKind::Decision,
                TokenUsage::new(1, 0),
                duration_secs,
            );
            let _ = per_req;
            return;
        }
        self.usage.record(
            "gateway",
            &self.config.model,
            LlmCallKind::Decision,
            tokens,
            duration_secs,
        );
    }
}

/// Stable developer prefix placed first for prompt-cache locality.
pub const DECISIONS_SYSTEM_PREFIX: &str = concat!(
    "You are evaluating retrieval decisions for ReasonDB. ",
    "Answer each question strictly from the provided evidence. ",
    "Prefer precise probabilities over hedging."
);

/// Flat per-request USD price when the model is not token-priced.
pub fn per_request_price_usd(model: &str) -> Option<f64> {
    match model {
        "parallel/parallel-decisions-fast" | "parallel-decisions-fast" => Some(0.001),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decisions::config::DecisionProviderKind;
    use std::sync::Arc;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio::sync::Mutex;

    async fn spawn_mock_server(
        handler: Arc<Mutex<Vec<u8>>>,
        response_body: &'static str,
    ) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut buf = vec![0u8; 65536];
            let n = socket.read(&mut buf).await.unwrap();
            handler.lock().await.extend_from_slice(&buf[..n]);
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            socket.write_all(resp.as_bytes()).await.unwrap();
        });
        format!("http://{addr}/v1")
    }

    #[tokio::test]
    async fn client_posts_questions_and_parses_answers() {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let body = r#"{"model":"typesafe-ai/jev-1.14.0","answers":[{"type":"predicate","name":"c0","probability":0.91},{"type":"predicate","name":"c1","probability":0.12}],"usage":{"input_tokens":10,"output_tokens":0,"total_tokens":10}}"#;
        let base = spawn_mock_server(captured.clone(), body).await;

        let mut cfg = DecisionConfig {
            provider: DecisionProviderKind::Decisions,
            base_url: base,
            api_key: Some("test-key".into()),
            cache_enabled: false,
            ..DecisionConfig::default()
        };
        cfg.provider = DecisionProviderKind::Decisions;
        let client = DecisionsClient::from_config(cfg);
        let answers = client
            .decide(
                "query + section",
                vec![
                    DecisionQuestion::predicate("c0", "Is child 0 relevant?"),
                    DecisionQuestion::predicate("c1", "Is child 1 relevant?"),
                ],
            )
            .await
            .unwrap();
        assert_eq!(answers.len(), 2);
        assert!((answers[0].probability().unwrap() - 0.91).abs() < f32::EPSILON);

        let req = String::from_utf8(captured.lock().await.clone()).unwrap();
        // reqwest may lower-case header names; accept either form.
        let has_auth = req
            .to_ascii_lowercase()
            .contains("authorization: bearer test-key");
        assert!(
            has_auth,
            "expected Authorization bearer header in request, got:\n{req}"
        );
        assert!(req.contains("/v1/decisions") || req.contains(" /decisions"));
        assert!(req.contains("typesafe-ai/jev-1.14.0"));
        // Body must not include non-user roles (Gateway rejects developer/system).
        let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0);
        let json_body = &req[body_start..];
        assert!(
            !json_body.contains("\"role\":\"developer\"")
                && !json_body.contains("\"role\":\"system\"")
                && !json_body.contains("\"role\": \"developer\"")
                && !json_body.contains("\"role\": \"system\""),
            "request must not include non-user roles, got body:\n{json_body}"
        );
        assert!(
            json_body.contains("\"role\":\"user\"") || json_body.contains("\"role\": \"user\""),
            "expected a user role message"
        );
        assert!(
            json_body.contains(DECISIONS_SYSTEM_PREFIX),
            "stable prefix must be folded into the user message"
        );
    }

    #[tokio::test]
    async fn request_has_only_user_roles() {
        let captured = Arc::new(Mutex::new(Vec::new()));
        let body = r#"{"model":"m","answers":[{"type":"predicate","name":"rel","probability":0.5}],"usage":{"input_tokens":1,"output_tokens":0}}"#;
        let base = spawn_mock_server(captured.clone(), body).await;
        let client = DecisionsClient::from_config(DecisionConfig {
            provider: DecisionProviderKind::Decisions,
            base_url: base,
            api_key: Some("k".into()),
            cache_enabled: false,
            ..DecisionConfig::default()
        });
        let _ = client
            .decide("evidence", vec![DecisionQuestion::predicate("rel", "ok?")])
            .await
            .unwrap();
        let req = String::from_utf8(captured.lock().await.clone()).unwrap();
        let body_start = req.find("\r\n\r\n").map(|i| i + 4).unwrap_or(0);
        let json_body = &req[body_start..];
        // Parse the JSON request and assert every message role is "user".
        let parsed: serde_json::Value = serde_json::from_str(json_body).unwrap();
        let messages = parsed["input"].as_array().expect("input messages array");
        assert!(!messages.is_empty());
        for msg in messages {
            assert_eq!(
                msg["role"].as_str(),
                Some("user"),
                "unexpected role in {msg}"
            );
        }
    }

    #[tokio::test]
    async fn cache_avoids_second_http_call() {
        // First call hits mock; second should be served from cache (no second accept).
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hits = Arc::new(std::sync::atomic::AtomicU32::new(0));
        let hits2 = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                hits2.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let mut buf = vec![0u8; 65536];
                let _ = socket.read(&mut buf).await;
                let body = r#"{"model":"m","answers":[{"type":"predicate","name":"rel","probability":0.77}],"usage":{"input_tokens":5,"output_tokens":0}}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            }
        });

        let cfg = DecisionConfig {
            provider: DecisionProviderKind::Decisions,
            base_url: format!("http://{addr}/v1"),
            api_key: Some("k".into()),
            cache_enabled: true,
            cache_size: 32,
            cache_ttl_secs: 60,
            ..DecisionConfig::default()
        };
        let client = DecisionsClient::from_config(cfg);
        let q = vec![DecisionQuestion::predicate("rel", "enough?")];
        let a1 = client.decide("same input", q.clone()).await.unwrap();
        let a2 = client.decide("same input", q).await.unwrap();
        assert_eq!(a1[0].probability(), a2[0].probability());
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(client.cache_stats().hits, 1);
    }
}
