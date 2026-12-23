//! Rate limiting middleware for axum
//!
//! Provides rate limiting per API key or IP address.

use axum::{
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use reasondb_core::ratelimit::{ClientId, RateLimitResult, RateLimitStore};
use std::net::SocketAddr;
use std::sync::Arc;

/// Rate limit headers
pub mod headers {
    pub const X_RATELIMIT_LIMIT: &str = "X-RateLimit-Limit";
    pub const X_RATELIMIT_REMAINING: &str = "X-RateLimit-Remaining";
    pub const X_RATELIMIT_RESET: &str = "X-RateLimit-Reset";
    pub const RETRY_AFTER: &str = "Retry-After";
}

/// Rate limit error response
#[derive(Debug)]
pub struct RateLimitError {
    pub result: RateLimitResult,
}

impl IntoResponse for RateLimitError {
    fn into_response(self) -> Response {
        let retry_after = self.result.retry_after_secs.unwrap_or(60);

        let body = serde_json::json!({
            "error": {
                "code": "RATE_LIMITED",
                "message": format!(
                    "Rate limit exceeded. Try again in {} seconds.",
                    retry_after
                ),
                "retry_after": retry_after,
                "limit": self.result.limit,
            }
        });

        let mut response = (StatusCode::TOO_MANY_REQUESTS, axum::Json(body)).into_response();

        // Add rate limit headers
        let headers = response.headers_mut();
        headers.insert(
            headers::X_RATELIMIT_LIMIT,
            HeaderValue::from_str(&self.result.limit.to_string()).unwrap(),
        );
        headers.insert(
            headers::X_RATELIMIT_REMAINING,
            HeaderValue::from_str("0").unwrap(),
        );
        headers.insert(
            headers::X_RATELIMIT_RESET,
            HeaderValue::from_str(&self.result.reset_after_secs.to_string()).unwrap(),
        );
        headers.insert(
            headers::RETRY_AFTER,
            HeaderValue::from_str(&retry_after.to_string()).unwrap(),
        );

        response
    }
}

/// Add rate limit headers to a response
pub fn add_rate_limit_headers(headers: &mut HeaderMap, result: &RateLimitResult) {
    if result.limit > 0 {
        if let Ok(v) = HeaderValue::from_str(&result.limit.to_string()) {
            headers.insert(headers::X_RATELIMIT_LIMIT, v);
        }
        if let Ok(v) = HeaderValue::from_str(&result.remaining.to_string()) {
            headers.insert(headers::X_RATELIMIT_REMAINING, v);
        }
        if let Ok(v) = HeaderValue::from_str(&result.reset_after_secs.to_string()) {
            headers.insert(headers::X_RATELIMIT_RESET, v);
        }
    }
}

/// Parse `REASONDB_TRUSTED_PROXIES` (comma-separated IPs or CIDRs).
/// Defaults to empty so forwarding headers from untrusted peers are never trusted.
pub fn parse_trusted_proxies(raw: Option<&str>) -> Vec<ipnet::IpNet> {
    raw.unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .filter_map(|entry| {
            if let Ok(net) = entry.parse::<ipnet::IpNet>() {
                Some(net)
            } else if let Ok(ip) = entry.parse::<std::net::IpAddr>() {
                Some(ipnet::IpNet::from(ip))
            } else {
                tracing::warn!(
                    "Skipping invalid REASONDB_TRUSTED_PROXIES entry: '{}'",
                    entry
                );
                None
            }
        })
        .collect()
}

/// Process-wide cached trusted proxy CIDRs parsed from `REASONDB_TRUSTED_PROXIES`.
pub fn trusted_proxies_from_env() -> &'static [ipnet::IpNet] {
    static TRUSTED: std::sync::OnceLock<Vec<ipnet::IpNet>> = std::sync::OnceLock::new();
    TRUSTED.get_or_init(|| {
        let raw = std::env::var("REASONDB_TRUSTED_PROXIES").ok();
        parse_trusted_proxies(raw.as_deref())
    })
}

fn is_trusted_proxy(peer_ip: std::net::IpAddr, trusted: &[ipnet::IpNet]) -> bool {
    trusted.iter().any(|net| net.contains(&peer_ip))
}

/// Resolve client IP address from the peer socket address, honoring `X-Forwarded-For` /
/// `X-Real-IP` only when the connecting peer IP matches `trusted_proxies`.
pub fn resolve_client_ip(
    headers: &HeaderMap,
    addr: Option<SocketAddr>,
    trusted_proxies: &[ipnet::IpNet],
) -> String {
    let trust_forwarded = addr.is_some_and(|a| is_trusted_proxy(a.ip(), trusted_proxies));

    if trust_forwarded {
        if let Some(ip) = headers
            .get("X-Forwarded-For")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return ip.to_string();
        }
        if let Some(ip) = headers
            .get("X-Real-IP")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return ip.to_string();
        }
    }

    addr.map(|a| a.ip().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// Extract client identifier from request.
///
/// Only a pre-validated API key identifier (`validated_key_id`) gets its own key bucket
/// (hashed via HMAC-SHA-256). Unauthenticated or invalid keys are always bucketed by
/// client IP to prevent rate-limit bypass and `redb` bucket pollution.
pub fn extract_client_id(
    headers: &HeaderMap,
    addr: Option<SocketAddr>,
    trusted_proxies: &[ipnet::IpNet],
    validated_key_id: Option<&str>,
    store: &RateLimitStore,
) -> ClientId {
    if let Some(key_id) = validated_key_id {
        return ClientId::from_key(store.hash_key_id(key_id));
    }
    ClientId::from_ip(resolve_client_ip(headers, addr, trusted_proxies))
}

fn extract_raw_api_key(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer ").map(|s| s.trim().to_string()))
        .or_else(|| {
            headers
                .get("X-API-Key")
                .and_then(|v| v.to_str().ok())
                .map(|s| s.trim().to_string())
        })
        .filter(|s| !s.is_empty())
}

fn resolve_validated_key_id<R: reasondb_core::llm::ReasoningEngine>(
    state: &crate::state::AppState<R>,
    raw_key: &str,
) -> Option<String> {
    if let Some(ref master) = state.config.auth.master_key {
        if reasondb_core::security::constant_time_eq_str(raw_key, master) {
            return Some("master".to_string());
        }
    }
    match state.api_key_store.find_by_raw_key(raw_key) {
        Ok(Some(key)) if key.is_valid() => Some(key.id),
        _ => None,
    }
}

/// Paths exempt from rate limiting (polling and health endpoints)
fn is_rate_limit_exempt(path: &str) -> bool {
    path.starts_with("/v1/jobs") || path == "/health" || path == "/metrics"
}

/// Rate limiting middleware
pub async fn rate_limit_middleware<
    R: reasondb_core::llm::ReasoningEngine + Clone + Send + Sync + 'static,
>(
    State(state): State<Arc<crate::state::AppState<R>>>,
    request: Request,
    next: Next,
) -> Response {
    let store = &state.rate_limit_store;
    // Skip rate limiting if disabled
    if !store.is_enabled() {
        return next.run(request).await;
    }

    // Skip rate limiting for exempt endpoints
    if is_rate_limit_exempt(request.uri().path()) {
        return next.run(request).await;
    }

    // Extract client identifier
    let headers = request.headers();
    let addr = request
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|ci| ci.0);
    let validated_key_id =
        extract_raw_api_key(headers).and_then(|raw| resolve_validated_key_id(&state, &raw));
    let client_id = extract_client_id(
        headers,
        addr,
        trusted_proxies_from_env(),
        validated_key_id.as_deref(),
        store,
    );

    // Check rate limit
    let result = store.check(&client_id);

    if !result.allowed {
        return RateLimitError { result }.into_response();
    }

    // Continue with request
    let mut response = next.run(request).await;

    // Add rate limit headers to response
    add_rate_limit_headers(response.headers_mut(), &result);

    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;
    use reasondb_core::ratelimit::RateLimitConfig;

    #[test]
    fn test_unvalidated_api_key_buckets_by_ip() {
        let store = RateLimitStore::new(RateLimitConfig::default());
        let mut headers = HeaderMap::new();
        headers.insert(
            header::AUTHORIZATION,
            HeaderValue::from_static("Bearer fake_rotating_key_1"),
        );
        let addr: SocketAddr = "203.0.113.10:12345".parse().unwrap();

        let client_id = extract_client_id(&headers, Some(addr), &[], None, &store);
        assert!(matches!(client_id, ClientId::IpAddress(ip) if ip == "203.0.113.10"));
    }

    #[test]
    fn test_validated_api_key_hashes_bucket_id() {
        let store = RateLimitStore::new(RateLimitConfig::default());
        let headers = HeaderMap::new();
        let addr: SocketAddr = "203.0.113.10:12345".parse().unwrap();

        let client_id = extract_client_id(&headers, Some(addr), &[], Some("key_abc123"), &store);
        assert!(
            matches!(client_id, ClientId::ApiKey(k) if k.starts_with("hmac:") && !k.contains("key_abc123"))
        );
    }

    #[test]
    fn test_untrusted_peer_ignores_forwarded_headers() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "X-Forwarded-For",
            HeaderValue::from_static("10.0.0.1, 192.168.1.1"),
        );
        headers.insert("X-Real-IP", HeaderValue::from_static("10.0.0.2"));
        let addr: SocketAddr = "198.51.100.5:4321".parse().unwrap();

        let ip = resolve_client_ip(&headers, Some(addr), &[]);
        assert_eq!(ip, "198.51.100.5");
    }

    #[test]
    fn test_trusted_proxy_honors_forwarded_header() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "X-Forwarded-For",
            HeaderValue::from_static("203.0.113.42, 10.0.0.1"),
        );
        let addr: SocketAddr = "10.0.0.1:4321".parse().unwrap();
        let trusted = parse_trusted_proxies(Some("10.0.0.0/8"));

        let ip = resolve_client_ip(&headers, Some(addr), &trusted);
        assert_eq!(ip, "203.0.113.42");
    }

    #[test]
    fn test_rate_limit_exempt_jobs_path() {
        assert!(is_rate_limit_exempt("/v1/jobs"));
        assert!(is_rate_limit_exempt("/v1/jobs/job_123"));
        assert!(is_rate_limit_exempt("/v1/jobs/job_abc/status"));
    }

    #[test]
    fn test_rate_limit_exempt_health_and_metrics() {
        assert!(is_rate_limit_exempt("/health"));
        assert!(is_rate_limit_exempt("/metrics"));
    }

    #[test]
    fn test_rate_limit_not_exempt_api_paths() {
        assert!(!is_rate_limit_exempt("/v1/tables"));
        assert!(!is_rate_limit_exempt("/v1/documents"));
        assert!(!is_rate_limit_exempt("/v1/ingest/text"));
        assert!(!is_rate_limit_exempt("/v1/search"));
        assert!(!is_rate_limit_exempt("/"));
    }
}
