//! Opt-in CORS configuration for cross-origin browser clients.
//!
//! Configured via environment variables or CLI flags:
//! - `REASONDB_CORS_ORIGINS`: comma-separated list of allowed origins (for example
//!   `https://cloud.reasondb.ai,http://localhost:5173`), or `*` for wildcard without credentials.
//!   When unset or empty, cross-origin requests are not granted CORS headers.
//! - `REASONDB_CORS_ALLOW_CREDENTIALS`: optional boolean (default `false`). Ignored and forced
//!   to `false` when `REASONDB_CORS_ORIGINS=*`.

use axum::http::{header, HeaderName, HeaderValue, Method};
use std::time::Duration;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tracing::warn;

/// Allowed origin strategy for HTTP CORS responses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum CorsMode {
    /// Do not attach CORS headers (default, strict opt-in).
    #[default]
    Disabled,
    /// Allow any origin (`Access-Control-Allow-Origin: *`) without credentials.
    Any,
    /// Allow only the listed exact origins.
    Origins(Vec<String>),
}

/// Server CORS configuration.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CorsConfig {
    /// Origin allow policy.
    pub mode: CorsMode,
    /// Allow cookies/credentials on explicit-origin requests only.
    pub allow_credentials: bool,
}

impl CorsConfig {
    /// Return a disabled CORS config (no cross-origin headers sent).
    pub fn disabled() -> Self {
        Self {
            mode: CorsMode::Disabled,
            allow_credentials: false,
        }
    }

    /// Build a `CorsConfig` from `REASONDB_CORS_ORIGINS` and `REASONDB_CORS_ALLOW_CREDENTIALS`.
    pub fn from_env() -> Self {
        let origins = std::env::var("REASONDB_CORS_ORIGINS").ok();
        let allow_credentials = std::env::var("REASONDB_CORS_ALLOW_CREDENTIALS")
            .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
            .unwrap_or(false);
        Self::from_raw(origins.as_deref(), allow_credentials)
    }

    /// Parse raw origin configuration string and credentials flag safely.
    pub fn from_raw(origins_raw: Option<&str>, allow_credentials: bool) -> Self {
        let entries: Vec<&str> = origins_raw
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();

        if entries.is_empty() {
            return Self::disabled();
        }

        if entries.contains(&"*") {
            if allow_credentials {
                warn!(
                    "Ignoring REASONDB_CORS_ALLOW_CREDENTIALS=true because REASONDB_CORS_ORIGINS \
                     includes wildcard '*'. Browsers forbid wildcard origins with credentials."
                );
            }
            return Self {
                mode: CorsMode::Any,
                allow_credentials: false,
            };
        }

        let mut valid_origins = Vec::new();
        for entry in entries {
            let trimmed = entry.trim_end_matches('/');
            let valid_scheme = trimmed.starts_with("https://")
                || trimmed.starts_with("http://")
                || trimmed.starts_with("tauri://");
            let rest = trimmed.split_once("://").map(|(_, r)| r).unwrap_or("");
            let has_path_or_query =
                rest.is_empty() || rest.contains('/') || rest.contains('?') || rest.contains('#');
            if !valid_scheme || has_path_or_query || HeaderValue::from_str(trimmed).is_err() {
                warn!("Skipping invalid CORS origin entry: '{}'", entry);
                continue;
            }
            if !valid_origins.iter().any(|o| o == trimmed) {
                valid_origins.push(trimmed.to_string());
            }
        }

        if valid_origins.is_empty() {
            Self::disabled()
        } else {
            Self {
                mode: CorsMode::Origins(valid_origins),
                allow_credentials,
            }
        }
    }

    /// Returns true when CORS headers will be emitted.
    pub fn is_enabled(&self) -> bool {
        !matches!(self.mode, CorsMode::Disabled)
    }

    /// Build a `tower_http::cors::CorsLayer` for this configuration, or `None` if disabled.
    pub fn build_layer(&self) -> Option<CorsLayer> {
        let methods = [
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
            Method::HEAD,
        ];
        let headers = [
            header::AUTHORIZATION,
            HeaderName::from_static("x-api-key"),
            header::CONTENT_TYPE,
            header::ACCEPT,
        ];

        let expose = [
            header::CONTENT_TYPE,
            HeaderName::from_static("x-ratelimit-limit"),
            HeaderName::from_static("x-ratelimit-remaining"),
            header::RETRY_AFTER,
        ];

        match &self.mode {
            CorsMode::Disabled => None,
            CorsMode::Any => Some(
                CorsLayer::new()
                    .allow_origin(Any)
                    .allow_methods(methods)
                    .allow_headers(headers)
                    .expose_headers(expose)
                    .max_age(Duration::from_secs(600)),
            ),
            CorsMode::Origins(origins) => {
                let values: Vec<HeaderValue> = origins
                    .iter()
                    .filter_map(|o| HeaderValue::from_str(o).ok())
                    .collect();
                if values.is_empty() {
                    return None;
                }
                let layer = CorsLayer::new()
                    .allow_origin(AllowOrigin::list(values))
                    .allow_methods(methods)
                    .allow_headers(headers)
                    .expose_headers(expose)
                    .max_age(Duration::from_secs(600));
                if self.allow_credentials {
                    Some(layer.allow_credentials(true))
                } else {
                    Some(layer)
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
        routing::post,
        Router,
    };
    use tower::ServiceExt;

    fn test_router(config: &CorsConfig) -> Router {
        let mut router = Router::new().route("/v1/query", post(|| async { "ok" }));
        if let Some(layer) = config.build_layer() {
            router = router.layer(layer);
        }
        router
    }

    #[test]
    fn from_raw_defaults_to_disabled() {
        assert_eq!(CorsConfig::from_raw(None, false), CorsConfig::disabled());
        assert_eq!(
            CorsConfig::from_raw(Some(""), false),
            CorsConfig::disabled()
        );
        assert_eq!(
            CorsConfig::from_raw(Some("  ,  "), true),
            CorsConfig::disabled()
        );
    }

    #[test]
    fn from_raw_wildcard_disables_credentials() {
        let cfg = CorsConfig::from_raw(Some("*"), true);
        assert_eq!(cfg.mode, CorsMode::Any);
        assert!(!cfg.allow_credentials);
    }

    #[test]
    fn from_raw_parses_and_normalizes_origins() {
        let cfg = CorsConfig::from_raw(
            Some("https://cloud.reasondb.ai/, http://localhost:5173, invalid, https://cloud.reasondb.ai"),
            false,
        );
        assert_eq!(
            cfg.mode,
            CorsMode::Origins(vec![
                "https://cloud.reasondb.ai".to_string(),
                "http://localhost:5173".to_string(),
            ])
        );
        assert!(!cfg.allow_credentials);
    }

    #[tokio::test]
    async fn disabled_cors_omits_allow_origin_header() {
        let app = test_router(&CorsConfig::disabled());
        let resp = app
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/v1/query")
                    .header(header::ORIGIN, "https://cloud.reasondb.ai")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
    }

    #[tokio::test]
    async fn wildcard_cors_allows_origin_without_credentials() {
        let cfg = CorsConfig::from_raw(Some("*"), true);
        let app = test_router(&cfg);
        let resp = app
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/v1/query")
                    .header(header::ORIGIN, "https://cloud.reasondb.ai")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                    .header(
                        header::ACCESS_CONTROL_REQUEST_HEADERS,
                        "authorization,x-api-key,content-type",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some("*")
        );
        assert!(resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
            .is_none());
    }

    #[tokio::test]
    async fn explicit_allowlist_allows_matching_origin_and_blocks_others() {
        let cfg = CorsConfig::from_raw(
            Some("https://cloud.reasondb.ai,http://localhost:5173"),
            true,
        );

        let allowed_resp = test_router(&cfg)
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/v1/query")
                    .header(header::ORIGIN, "https://cloud.reasondb.ai")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                    .header(
                        header::ACCESS_CONTROL_REQUEST_HEADERS,
                        "x-api-key,authorization,content-type",
                    )
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(allowed_resp.status(), StatusCode::OK);
        assert_eq!(
            allowed_resp
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some("https://cloud.reasondb.ai")
        );
        assert_eq!(
            allowed_resp
                .headers()
                .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
                .and_then(|v| v.to_str().ok()),
            Some("true")
        );
        let allow_headers = allowed_resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_HEADERS)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_ascii_lowercase();
        assert!(allow_headers.contains("x-api-key"));
        assert!(allow_headers.contains("authorization"));
        assert!(allow_headers.contains("content-type"));

        let blocked_resp = test_router(&cfg)
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/v1/query")
                    .header(header::ORIGIN, "https://evil.example")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "POST")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(blocked_resp
            .headers()
            .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
            .is_none());
    }

    #[tokio::test]
    async fn preflight_succeeds_without_api_key_when_cors_wraps_auth() {
        use axum::middleware;

        async fn reject_unauth(
            _req: axum::extract::Request,
            _next: middleware::Next,
        ) -> StatusCode {
            StatusCode::UNAUTHORIZED
        }

        let cfg = CorsConfig::from_raw(Some("https://cloud.reasondb.ai"), false);
        let app = Router::new()
            .route("/v1/tables", axum::routing::get(|| async { "ok" }))
            .layer(middleware::from_fn(reject_unauth))
            .layer(cfg.build_layer().unwrap());

        let resp = app
            .oneshot(
                Request::builder()
                    .method(Method::OPTIONS)
                    .uri("/v1/tables")
                    .header(header::ORIGIN, "https://cloud.reasondb.ai")
                    .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
                    .header(header::ACCESS_CONTROL_REQUEST_HEADERS, "x-api-key")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        assert_eq!(
            resp.headers()
                .get(header::ACCESS_CONTROL_ALLOW_ORIGIN)
                .and_then(|v| v.to_str().ok()),
            Some("https://cloud.reasondb.ai")
        );
    }

    #[test]
    fn from_raw_rejects_invalid_schemes_and_keeps_tauri_origin() {
        let cfg = CorsConfig::from_raw(
            Some("ftp://bad.example, https://good.example/path, https://good.example?x=1, tauri://localhost"),
            false,
        );
        assert_eq!(
            cfg.mode,
            CorsMode::Origins(vec!["tauri://localhost".to_string()])
        );
    }
}
