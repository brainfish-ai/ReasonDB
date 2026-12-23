//! Security hardening integration tests for `reasondb-server`.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use reasondb_core::auth::ApiKeyStore;
use reasondb_core::llm::config::{LlmModelConfig, LlmOptions, LlmSettings};
use reasondb_core::llm::dynamic::DynamicReasoner;
use reasondb_core::llm::MockReasoner;
use reasondb_core::ratelimit::RateLimitConfig;
use reasondb_core::store::NodeStore;
use reasondb_core::text_index::TextIndex;
use reasondb_server::{create_server, routes, AppState, AuthConfig, CorsConfig, ServerConfig};
use tower::ServiceExt;

fn build_mock_state(
    auth_enabled: bool,
    master_key: Option<&str>,
    rate_limit: RateLimitConfig,
    cors: CorsConfig,
) -> (Arc<AppState<MockReasoner>>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("test.redb");
    let index_path = dir.path().join("index");
    let db = Arc::new(reasondb_core::open_database(&db_path).unwrap());
    let store = NodeStore::from_db(Arc::clone(&db)).unwrap();
    let text_index = TextIndex::open(&index_path).unwrap();
    let api_key_store = ApiKeyStore::new(db).unwrap();
    let enable_cors = cors.is_enabled();
    let config = ServerConfig {
        host: "127.0.0.1".into(),
        port: 0,
        db_path: db_path.to_string_lossy().into_owned(),
        enable_cors,
        cors,
        auth: AuthConfig {
            enabled: auth_enabled,
            master_key: master_key.map(str::to_string),
        },
        rate_limit,
        ..ServerConfig::default()
    };
    let (state, _rx) = AppState::new(
        store,
        text_index,
        MockReasoner::new(),
        api_key_store,
        config,
    );
    (Arc::new(state), dir)
}

fn build_dynamic_state(master_key: &str) -> (Arc<AppState<DynamicReasoner>>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("dyn.redb");
    let index_path = dir.path().join("index");
    let db = Arc::new(reasondb_core::open_database(&db_path).unwrap());
    let store = NodeStore::from_db(Arc::clone(&db)).unwrap();
    let text_index = TextIndex::open(&index_path).unwrap();
    let api_key_store = ApiKeyStore::new(db).unwrap();

    let cfg = LlmModelConfig {
        provider: "openai".into(),
        api_key: Some("sk-stored-super-secret-value-12345".into()),
        model: Some("gpt-5-mini".into()),
        base_url: Some("https://api.openai.com/v1".into()),
        region: None,
        options: LlmOptions::default(),
    };
    let settings = LlmSettings {
        ingestion: cfg.clone(),
        retrieval: cfg,
    };
    store.set_llm_settings(&settings).unwrap();
    let reasoner = DynamicReasoner::from_settings(&settings).unwrap();

    let config = ServerConfig {
        host: "127.0.0.1".into(),
        port: 0,
        db_path: db_path.to_string_lossy().into_owned(),
        auth: AuthConfig {
            enabled: true,
            master_key: Some(master_key.to_string()),
        },
        rate_limit: RateLimitConfig {
            enabled: false,
            ..RateLimitConfig::default()
        },
        ..ServerConfig::default()
    };
    let (state, _rx) = AppState::new(store, text_index, reasoner, api_key_store, config);
    (Arc::new(state), dir)
}

#[tokio::test]
async fn metrics_requires_auth_when_enabled_and_health_stays_public() {
    let (state, _dir) = build_mock_state(
        true,
        Some("test-master-secret-key"),
        RateLimitConfig {
            enabled: false,
            ..RateLimitConfig::default()
        },
        CorsConfig::disabled(),
    );
    let app = create_server(state);

    let health_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health_resp.status(), StatusCode::OK);

    let metrics_unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(metrics_unauth.status(), StatusCode::UNAUTHORIZED);

    let metrics_auth = app
        .oneshot(
            Request::builder()
                .uri("/metrics")
                .header("X-API-Key", "test-master-secret-key")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    // Handler returns 500 only if Prometheus recorder wasn't initialized in this test binary;
    // either way auth middleware did not reject it.
    assert_ne!(metrics_auth.status(), StatusCode::UNAUTHORIZED);
    assert_ne!(metrics_auth.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn query_endpoint_rejects_oversized_3mb_body_with_413() {
    let (state, _dir) = build_mock_state(
        false,
        None,
        RateLimitConfig {
            enabled: false,
            ..RateLimitConfig::default()
        },
        CorsConfig::disabled(),
    );
    let app = create_server(state);

    let big_query = "a".repeat(3 * 1024 * 1024);
    let payload = format!(r#"{{"query":"{}"}}"#, big_query);
    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/query")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn cors_exposes_rate_limit_headers() {
    let cors = CorsConfig::from_raw(Some("https://app.example.com"), false);
    let (state, _dir) = build_mock_state(
        false,
        None,
        RateLimitConfig {
            enabled: false,
            ..RateLimitConfig::default()
        },
        cors,
    );
    let app = create_server(state);

    let resp = app
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/health")
                .header(header::ORIGIN, "https://app.example.com")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let exposed = resp
        .headers()
        .get(header::ACCESS_CONTROL_EXPOSE_HEADERS)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    assert!(exposed.contains("x-ratelimit-limit"));
    assert!(exposed.contains("x-ratelimit-remaining"));
    assert!(exposed.contains("retry-after"));
}

#[tokio::test]
async fn llm_test_blocks_sentinel_unmask_to_changed_base_url_and_ssrf() {
    let master = "master-key-for-config-test";
    let (state, _dir) = build_dynamic_state(master);
    let app = routes::config::config_routes(state);

    // Attempt to exfiltrate stored key by sending masked sentinel with attacker base_url
    let exfil_body = serde_json::json!({
        "ingestion": {
            "provider": "openai",
            "api_key": "****",
            "base_url": "https://attacker.example/v1"
        }
    })
    .to_string();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/config/llm/test")
                .header(header::CONTENT_TYPE, "application/json")
                .header("X-API-Key", master)
                .body(Body::from(exfil_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);

    // Attempt SSRF to metadata IP with explicit new key
    let ssrf_body = serde_json::json!({
        "ingestion": {
            "provider": "vertex",
            "api_key": "fake-key-for-ssrf-test",
            "base_url": "http://169.254.169.254/latest/meta-data/"
        }
    })
    .to_string();
    let ssrf_resp = app
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/config/llm/test")
                .header(header::CONTENT_TYPE, "application/json")
                .header("X-API-Key", master)
                .body(Body::from(ssrf_body))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ssrf_resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn rate_limiter_blocks_spoofed_xff_and_rotating_fake_keys_and_hashes_redb() {
    let (state, _dir) = build_mock_state(
        false,
        Some("real-master-key-123"),
        RateLimitConfig {
            requests_per_minute: 60,
            requests_per_hour: 1000,
            burst_size: 2,
            enabled: true,
        },
        CorsConfig::disabled(),
    );
    let rl_store = state.rate_limit_store.clone();
    let db_store = state.store.clone();
    let app = create_server(state);

    // Rotate both X-Forwarded-For and fake X-API-Key headers from the same peer.
    let mut hit_429 = false;
    for i in 0..4 {
        let mut req = Request::builder()
            .method(Method::GET)
            .uri("/v1/tables")
            .header("X-Forwarded-For", format!("198.51.100.{}", i))
            .header("X-API-Key", format!("rdb_fake_key_{}", i))
            .body(Body::empty())
            .unwrap();
        req.extensions_mut().insert(axum::extract::ConnectInfo(
            "203.0.113.7:50000".parse::<std::net::SocketAddr>().unwrap(),
        ));
        let resp = app.clone().oneshot(req).await.unwrap();
        if resp.status() == StatusCode::TOO_MANY_REQUESTS {
            hit_429 = true;
            break;
        }
    }
    assert!(
        hit_429,
        "Rotating spoofed X-Forwarded-For and fake X-API-Key must still hit 429"
    );

    // Also trigger a valid master-key request and persist snapshots to redb.
    let mut req = Request::builder()
        .method(Method::GET)
        .uri("/v1/tables")
        .header("X-API-Key", "real-master-key-123")
        .body(Body::empty())
        .unwrap();
    req.extensions_mut().insert(axum::extract::ConnectInfo(
        "203.0.113.8:50001".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let _ = app.oneshot(req).await.unwrap();

    let snaps = rl_store.export_snapshots();
    let refs: Vec<(&str, _)> = snaps.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
    db_store.save_rate_limits(&refs).unwrap();

    let loaded = db_store.load_all_rate_limits().unwrap();
    for (k, _) in &loaded {
        assert!(!k.contains("real-master-key-123"));
        assert!(!k.contains("rdb_fake_key_"));
    }
    assert!(loaded.iter().any(|(k, _)| k.starts_with("key:hmac:")));
}

#[test]
fn llm_settings_encrypted_at_rest_in_redb_when_key_set() {
    use reasondb_core::security::{SecretCipher, ENCRYPTED_SECRET_PREFIX};
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("enc.redb");
    let store = NodeStore::open(&db_path).unwrap();

    let cipher = SecretCipher::from_key_bytes(&[0x11u8; 32]).unwrap();

    let secret = "sk-plaintext-must-not-hit-disk-987654";
    let cfg = LlmModelConfig {
        provider: "openai".into(),
        api_key: Some(secret.into()),
        model: Some("gpt-5-mini".into()),
        base_url: None,
        region: None,
        options: LlmOptions::default(),
    };
    let settings = LlmSettings {
        ingestion: cfg.clone(),
        retrieval: cfg,
    };
    store
        .set_llm_settings_with_cipher(&settings, &cipher)
        .unwrap();

    // Verify raw redb file bytes do not contain the plaintext secret.
    let loaded = store
        .get_llm_settings_with_cipher(&cipher)
        .unwrap()
        .unwrap();
    assert_eq!(loaded.ingestion.api_key.as_deref(), Some(secret));

    let raw_bytes = std::fs::read(&db_path).unwrap();
    let raw_lossy = String::from_utf8_lossy(&raw_bytes);
    assert!(
        !raw_lossy.contains(secret),
        "Plaintext LLM API key leaked into redb file bytes"
    );
    assert!(
        raw_lossy.contains(ENCRYPTED_SECRET_PREFIX),
        "Expected enc:v1: encrypted payload in redb"
    );
}
