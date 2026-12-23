//! LLM configuration endpoints
//!
//! Runtime management of ingestion and retrieval LLM settings.
//!
//! These routes are specific to `DynamicReasoner` because they need
//! hot-swap access. They are registered separately in `run_server()`.

use axum::{
    extract::State,
    routing::{get, patch, post, put},
    Json, Router,
};
use reasondb_core::llm::{
    config::LlmSettings,
    dynamic::{build_reasoner, DynamicReasoner},
    ReasoningEngine, SummarizationContext,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::info;

use crate::{
    error::{ApiError, ApiResult},
    state::AppState,
};

/// Partial update for LLM settings (PATCH request body)
#[derive(Debug, Deserialize)]
pub struct PatchLlmSettings {
    pub ingestion: Option<reasondb_core::llm::config::LlmModelConfig>,
    pub retrieval: Option<reasondb_core::llm::config::LlmModelConfig>,
}

/// Build the config sub-router (DynamicReasoner-specific).
///
/// Shares the server's configured CORS policy because these routes are merged
/// after `create_server` has already applied middleware to the main router.
pub fn config_routes(state: Arc<AppState<DynamicReasoner>>) -> Router {
    let cors_layer = if state.config.enable_cors {
        state.config.cors.build_layer()
    } else {
        None
    };

    let mut router = Router::new()
        .route("/v1/config/llm", get(get_llm_config))
        .route("/v1/config/llm", put(put_llm_config))
        .route("/v1/config/llm", patch(patch_llm_config))
        .route("/v1/config/llm/test", post(test_llm_config))
        .with_state(state.clone());

    router = router.layer(axum::middleware::from_fn_with_state(
        state.clone(),
        crate::auth_middleware,
    ));

    if state.config.rate_limit.enabled {
        router = router.layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::ratelimit::rate_limit_middleware,
        ));
    }

    router = router.layer(axum::middleware::from_fn(
        crate::metrics::metrics_middleware,
    ));
    router = router.layer(tower_http::trace::TraceLayer::new_for_http());

    if let Some(layer) = cors_layer {
        router = router.layer(layer);
    }

    router
}

fn validate_llm_base_url(cfg: &reasondb_core::llm::config::LlmModelConfig) -> ApiResult<()> {
    if let Some(ref url) = cfg.base_url {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            let allow_private = reasondb_core::security::allow_private_llm_base_urls();
            reasondb_core::security::validate_outbound_url(trimmed, allow_private).map_err(
                |e| {
                    ApiError::BadRequest(format!(
                        "Invalid or disallowed LLM base_url: {} (set {} = true to allow private/local endpoints)",
                        e,
                        reasondb_core::security::ALLOW_PRIVATE_LLM_BASE_URLS_ENV
                    ))
                },
            )?;
        }
    }
    Ok(())
}

fn redact_llm_error(err: &str, cfg: &reasondb_core::llm::config::LlmModelConfig) -> String {
    let scrubbed = reasondb_core::security::redact_secret_from_text(err, cfg.api_key.as_deref());
    // Never echo raw upstream provider HTTP error bodies back to callers, because
    // providers commonly echo partially masked API keys (e.g. `sk-abc***1234`).
    if let Some(pos) = scrubbed.find("ProviderResponseError:") {
        let after = scrubbed[pos + "ProviderResponseError:".len()..].trim();
        let status_summary = after.split(':').next().unwrap_or("").trim();
        let prefix = scrubbed[..pos].trim().trim_end_matches(':');
        if !status_summary.is_empty() && status_summary.len() <= 48 && !status_summary.contains('{')
        {
            return format!("{}: {} (upstream body redacted)", prefix, status_summary);
        }
        return format!("{}: upstream error (details redacted)", prefix);
    }
    if let Some(brace) = scrubbed.find('{') {
        let prefix = scrubbed[..brace].trim().trim_end_matches(':');
        if !prefix.is_empty() {
            return format!("{}: upstream error (details redacted)", prefix);
        }
        return "Upstream provider error (details redacted)".to_string();
    }
    let truncated: String = scrubbed.chars().take(240).collect();
    truncated
}

/// GET /v1/config/llm — return current settings (keys masked)
async fn get_llm_config(
    State(state): State<Arc<AppState<DynamicReasoner>>>,
) -> ApiResult<Json<LlmSettings>> {
    let settings = state
        .store
        .get_llm_settings()
        .map_err(|e| ApiError::Internal(format!("Failed to read LLM settings: {}", e)))?;

    match settings {
        Some(s) => Ok(Json(s.masked())),
        None => Err(ApiError::NotFound(
            "LLM settings not configured yet. PUT to /v1/config/llm to initialize.".into(),
        )),
    }
}

/// PUT /v1/config/llm — replace both ingestion and retrieval config
async fn put_llm_config(
    State(state): State<Arc<AppState<DynamicReasoner>>>,
    Json(settings): Json<LlmSettings>,
) -> ApiResult<Json<LlmSettings>> {
    // If the client sent back masked API keys (the values we returned from GET),
    // restore the real stored keys so we don't overwrite them with the sentinel.
    let settings = if let Some(stored) = state
        .store
        .get_llm_settings()
        .map_err(|e| ApiError::Internal(format!("Failed to read LLM settings: {}", e)))?
    {
        LlmSettings {
            ingestion: settings
                .ingestion
                .unmask_with(&stored.ingestion)
                .map_err(|e| ApiError::BadRequest(e.to_string()))?,
            retrieval: settings
                .retrieval
                .unmask_with(&stored.retrieval)
                .map_err(|e| ApiError::BadRequest(e.to_string()))?,
        }
    } else {
        settings
    };

    validate_llm_base_url(&settings.ingestion)?;
    validate_llm_base_url(&settings.retrieval)?;
    validate_settings(&settings)?;

    let reasoner = state.reasoner.as_ref();
    reasoner.swap_all(&settings).map_err(|e| {
        ApiError::BadRequest(format!("Failed to build reasoner from new config: {}", e))
    })?;

    state.store.set_llm_settings(&settings).map_err(|e| {
        ApiError::Internal(format!("Settings applied but failed to persist: {}", e))
    })?;

    info!(
        ingestion_provider = settings.ingestion.provider,
        retrieval_provider = settings.retrieval.provider,
        "LLM settings updated (both)"
    );

    Ok(Json(settings.masked()))
}

/// PATCH /v1/config/llm — update ingestion and/or retrieval config
async fn patch_llm_config(
    State(state): State<Arc<AppState<DynamicReasoner>>>,
    Json(patch): Json<PatchLlmSettings>,
) -> ApiResult<Json<LlmSettings>> {
    let mut current = state
        .store
        .get_llm_settings()
        .map_err(|e| ApiError::Internal(format!("Failed to read LLM settings: {}", e)))?
        .ok_or_else(|| {
            ApiError::NotFound(
                "No LLM settings configured yet. Use PUT /v1/config/llm to initialize.".into(),
            )
        })?;

    let reasoner = state.reasoner.as_ref();

    if let Some(ingestion) = patch.ingestion {
        let ingestion = ingestion
            .unmask_with(&current.ingestion)
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        validate_llm_base_url(&ingestion)?;
        let new_r = build_reasoner(&ingestion)
            .map_err(|e| ApiError::BadRequest(format!("Invalid ingestion config: {}", e)))?;
        reasoner.swap_ingestion(new_r);
        current.ingestion = ingestion;
        info!(
            provider = current.ingestion.provider,
            "Ingestion LLM updated"
        );
    }

    if let Some(retrieval) = patch.retrieval {
        let retrieval = retrieval
            .unmask_with(&current.retrieval)
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        validate_llm_base_url(&retrieval)?;
        let new_r = build_reasoner(&retrieval)
            .map_err(|e| ApiError::BadRequest(format!("Invalid retrieval config: {}", e)))?;
        reasoner.swap_retrieval(new_r);
        current.retrieval = retrieval;
        info!(
            provider = current.retrieval.provider,
            "Retrieval LLM updated"
        );
    }

    state.store.set_llm_settings(&current).map_err(|e| {
        ApiError::Internal(format!("Settings applied but failed to persist: {}", e))
    })?;

    Ok(Json(current.masked()))
}

fn validate_settings(settings: &LlmSettings) -> ApiResult<()> {
    settings
        .ingestion
        .to_provider()
        .map_err(|e| ApiError::BadRequest(format!("Invalid ingestion provider config: {}", e)))?;
    settings
        .retrieval
        .to_provider()
        .map_err(|e| ApiError::BadRequest(format!("Invalid retrieval provider config: {}", e)))?;
    Ok(())
}

#[derive(Serialize)]
struct LlmTestResult {
    ingestion: LlmTestStatus,
    retrieval: LlmTestStatus,
}

#[derive(Serialize)]
struct LlmTestStatus {
    ok: bool,
    error: Option<String>,
    latency_ms: Option<u64>,
}

/// Optional request body for test endpoint — allows testing unsaved settings
#[derive(Debug, Deserialize)]
struct TestLlmConfigBody {
    ingestion: Option<reasondb_core::llm::config::LlmModelConfig>,
    retrieval: Option<reasondb_core::llm::config::LlmModelConfig>,
}

/// POST /v1/config/llm/test — test both ingestion and retrieval LLM connectivity.
/// If a request body with ingestion/retrieval settings is provided, those are tested
/// directly without being persisted (allows testing unsaved form values).
async fn test_llm_config(
    State(state): State<Arc<AppState<DynamicReasoner>>>,
    body: Option<Json<TestLlmConfigBody>>,
) -> ApiResult<Json<LlmTestResult>> {
    // Resolve the settings to test: prefer body fields, fall back to stored settings
    let stored = state
        .store
        .get_llm_settings()
        .map_err(|e| ApiError::Internal(format!("Failed to read LLM settings: {}", e)))?;

    let (ingestion_config, retrieval_config) = match body {
        Some(Json(b)) => {
            // For any field provided in the body, unmask against stored settings so
            // masked sentinel keys ("••••…") are transparently replaced with real ones.
            let base_ingestion = stored.as_ref().map(|s| &s.ingestion);
            let base_retrieval = stored.as_ref().map(|s| &s.retrieval);

            let ing = match (b.ingestion, base_ingestion) {
                (Some(cfg), Some(base)) => cfg
                    .unmask_with(base)
                    .map_err(|e| ApiError::BadRequest(e.to_string()))?,
                (Some(cfg), None) => cfg,
                (None, Some(base)) => base.clone(),
                (None, None) => {
                    return Err(ApiError::NotFound(
                        "No LLM settings configured yet. Use PUT /v1/config/llm to initialize."
                            .into(),
                    ))
                }
            };
            let ret = match (b.retrieval, base_retrieval) {
                (Some(cfg), Some(base)) => cfg
                    .unmask_with(base)
                    .map_err(|e| ApiError::BadRequest(e.to_string()))?,
                (Some(cfg), None) => cfg,
                (None, Some(base)) => base.clone(),
                (None, None) => {
                    return Err(ApiError::NotFound(
                        "No LLM settings configured yet. Use PUT /v1/config/llm to initialize."
                            .into(),
                    ))
                }
            };
            (ing, ret)
        }
        None => {
            let s = stored.ok_or_else(|| {
                ApiError::NotFound(
                    "No LLM settings configured yet. Use PUT /v1/config/llm to initialize.".into(),
                )
            })?;
            (s.ingestion, s.retrieval)
        }
    };

    validate_llm_base_url(&ingestion_config)?;
    validate_llm_base_url(&retrieval_config)?;

    let ingestion_reasoner = build_reasoner(&ingestion_config).map_err(|e| {
        ApiError::BadRequest(format!(
            "Cannot build ingestion reasoner: {}",
            redact_llm_error(&e.to_string(), &ingestion_config)
        ))
    })?;
    let retrieval_reasoner = build_reasoner(&retrieval_config).map_err(|e| {
        ApiError::BadRequest(format!(
            "Cannot build retrieval reasoner: {}",
            redact_llm_error(&e.to_string(), &retrieval_config)
        ))
    })?;

    let test_ctx = SummarizationContext {
        title: Some("test".into()),
        parent_summary: None,
        depth: 0,
        is_leaf: true,
    };

    let timeout = std::time::Duration::from_secs(15);

    let (ing_result, ret_result) = tokio::join!(
        async {
            let start = std::time::Instant::now();
            let res = tokio::time::timeout(
                timeout,
                ingestion_reasoner.summarize("Say hello in one word.", &test_ctx),
            )
            .await;
            let elapsed = start.elapsed().as_millis() as u64;
            match res {
                Ok(Ok(_)) => LlmTestStatus {
                    ok: true,
                    error: None,
                    latency_ms: Some(elapsed),
                },
                Ok(Err(e)) => LlmTestStatus {
                    ok: false,
                    error: Some(redact_llm_error(&e.to_string(), &ingestion_config)),
                    latency_ms: Some(elapsed),
                },
                Err(_) => LlmTestStatus {
                    ok: false,
                    error: Some("Timed out after 15s".into()),
                    latency_ms: Some(elapsed),
                },
            }
        },
        async {
            let start = std::time::Instant::now();
            let res = tokio::time::timeout(
                timeout,
                retrieval_reasoner.summarize("Say hello in one word.", &test_ctx),
            )
            .await;
            let elapsed = start.elapsed().as_millis() as u64;
            match res {
                Ok(Ok(_)) => LlmTestStatus {
                    ok: true,
                    error: None,
                    latency_ms: Some(elapsed),
                },
                Ok(Err(e)) => LlmTestStatus {
                    ok: false,
                    error: Some(redact_llm_error(&e.to_string(), &retrieval_config)),
                    latency_ms: Some(elapsed),
                },
                Err(_) => LlmTestStatus {
                    ok: false,
                    error: Some("Timed out after 15s".into()),
                    latency_ms: Some(elapsed),
                },
            }
        }
    );

    info!(
        ingestion_ok = ing_result.ok,
        retrieval_ok = ret_result.ok,
        "LLM config test completed"
    );

    // Update health state so routes reflect the latest connectivity result.
    if ing_result.ok {
        state.reasoner.mark_ingestion_healthy();
    } else {
        state.reasoner.mark_ingestion_unhealthy();
    }
    if ret_result.ok {
        state.reasoner.mark_retrieval_healthy();
    } else {
        state.reasoner.mark_retrieval_unhealthy();
    }

    Ok(Json(LlmTestResult {
        ingestion: ing_result,
        retrieval: ret_result,
    }))
}
