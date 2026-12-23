use axum::{
    extract::{Form, Path, Query, Request, State},
    http::{header, HeaderMap, Method, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{get, post},
    Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::Deserialize;
use std::net::IpAddr;

use crate::api::{CreateKeyRequest, IngestTextRequest, ReasonDbApi};
use crate::html;
use crate::state::{AppState, ConnectionConfig};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/cluster", get(cluster_get))
        .route("/cluster/nodes/add", post(cluster_add_node))
        .route("/cluster/nodes/remove", post(cluster_remove_node))
        .route("/backups", get(backups_get).post(backups_create))
        .route("/backups/{id}/verify", post(backups_verify))
        .route("/backups/{id}/restore", post(backups_restore))
        .route("/auth", get(auth_get))
        .route("/auth/keys", post(auth_create_key))
        .route("/auth/keys/{id}/revoke", post(auth_revoke_key))
        .route("/jobs", get(jobs_get))
        .route("/metrics", get(metrics_get))
        .route("/config", get(config_get))
        .route("/plugins", get(plugins_get))
        .route("/deploy", get(deploy_get))
        .route("/connect", get(connect_get).post(connect_post))
        .route("/tables", get(tables_get).post(tables_post))
        .route("/tables/{table_id}", get(table_detail))
        .route("/documents/{document_id}", get(document_detail))
        .route("/ingest", get(ingest_get).post(ingest_post))
        .route("/query", get(query_get).post(query_post))
        .route("/static/{file}", get(static_file))
        .route("/favicon.ico", get(favicon))
        .layer(middleware::from_fn(csrf_protect_middleware))
}

/// Reject cross-site state-changing requests (Origin / Sec-Fetch-Site checks).
async fn csrf_protect_middleware(request: Request, next: Next) -> Response {
    let method = request.method();
    if matches!(
        method,
        &Method::POST | &Method::PUT | &Method::PATCH | &Method::DELETE
    ) {
        let headers = request.headers();
        if let Some(sec_fetch) = headers.get("sec-fetch-site").and_then(|v| v.to_str().ok()) {
            if sec_fetch.eq_ignore_ascii_case("cross-site") {
                return (StatusCode::FORBIDDEN, "Cross-site request blocked").into_response();
            }
        }
        if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
            let host = headers
                .get(header::HOST)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("");
            let origin_host = url::Url::parse(origin)
                .ok()
                .and_then(|u| {
                    let h = u.host_str()?.to_string();
                    Some(match u.port() {
                        Some(p) => format!("{}:{}", h, p),
                        None => h,
                    })
                })
                .unwrap_or_default();
            if origin_host.is_empty() || !origin_host.eq_ignore_ascii_case(host) {
                return (StatusCode::FORBIDDEN, "CSRF origin check failed").into_response();
            }
        }
    }
    next.run(request).await
}

fn is_https_request(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(',')
                .next()
                .is_some_and(|p| p.trim().eq_ignore_ascii_case("https"))
        })
}

fn validate_webui_api_url(raw: &str, default_api_url: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    let parsed = url::Url::parse(trimmed).map_err(|e| format!("Invalid API URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => {}
        other => {
            return Err(format!(
                "Unsupported URL scheme '{other}'; only http and https are allowed"
            ))
        }
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| "API URL must include a hostname".to_string())?;
    let host_unbracketed = host.trim_start_matches('[').trim_end_matches(']');
    let host_lower = host_unbracketed.to_ascii_lowercase();

    // Always block cloud metadata endpoints.
    if host_lower == "metadata.google.internal" || host_lower == "metadata.azure.com" {
        return Err("API URL host is not allowed".to_string());
    }

    let allow_any = std::env::var("REASONDB_UI_ALLOW_ANY_URL")
        .map(|v| v.eq_ignore_ascii_case("true") || v == "1")
        .unwrap_or(false);
    let matches_default = trimmed.eq_ignore_ascii_case(default_api_url.trim_end_matches('/'));
    if !allow_any && !matches_default {
        if let Ok(ip) = host_unbracketed.parse::<IpAddr>() {
            let blocked_meta_or_link = match ip {
                IpAddr::V4(v4) => {
                    let o = v4.octets();
                    v4.is_link_local()
                        || o == [169, 254, 169, 254]
                        || v4.is_unspecified()
                        || (o[0] == 100 && (o[1] & 0xc0) == 64)
                }
                IpAddr::V6(v6) => {
                    if let Some(m) = v6.to_ipv4_mapped() {
                        m.is_link_local() || m.octets() == [169, 254, 169, 254]
                    } else {
                        (v6.segments()[0] & 0xffc0) == 0xfe80 || v6.is_unspecified()
                    }
                }
            };
            if blocked_meta_or_link {
                return Err("API URL targets a disallowed link-local/metadata IP".to_string());
            }
        }
    }

    Ok(trimmed.to_string())
}

async fn favicon() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "image/png")],
        include_bytes!("../../static/logo-white.png").as_slice(),
    )
        .into_response()
}

fn conn_from(jar: &CookieJar, state: &AppState) -> ConnectionConfig {
    let cookie_url = jar
        .get("rdb_api_url")
        .map(|c| c.value().to_string())
        .and_then(|u| validate_webui_api_url(&u, &state.default_api_url).ok());
    ConnectionConfig::from_state_and_cookies(
        state,
        cookie_url,
        jar.get("rdb_api_key").map(|c| c.value().to_string()),
    )
}

async fn health_opt(api: &ReasonDbApi) -> Option<crate::api::HealthResponse> {
    api.health().await.ok()
}

async fn home(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let cluster = api.cluster_status().await.ok();
    let nodes = api
        .cluster_nodes()
        .await
        .map(|r| r.nodes)
        .unwrap_or_default();
    let table_count = api.list_tables().await.ok().map(|t| t.total);
    let err = if cluster.is_none() && health.is_none() {
        Some("Could not reach ReasonDB API. Configure Connect.")
    } else {
        None
    };
    Html(html::home_page(
        &conn,
        health.as_ref(),
        cluster.as_ref(),
        &nodes,
        table_count,
        err,
    ))
}

async fn cluster_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let status = api.cluster_status().await;
    let nodes = api.cluster_nodes().await;
    match (status, nodes) {
        (Ok(s), Ok(n)) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            Some(&s),
            &n.nodes,
            None,
            None,
        )),
        (Err(e), Ok(n)) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            None,
            &n.nodes,
            None,
            Some(&e.user_message()),
        )),
        (Ok(s), Err(e)) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            Some(&s),
            &[],
            None,
            Some(&e.user_message()),
        )),
        (Err(e), Err(_)) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            None,
            &[],
            None,
            Some(&e.user_message()),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct AddNodeForm {
    node_id: String,
    raft_addr: String,
    #[serde(default)]
    api_addr: String,
}

async fn cluster_add_node(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<AddNodeForm>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let api_addr = form.api_addr.trim();
    let result = api
        .add_cluster_node(
            form.node_id.trim(),
            form.raft_addr.trim(),
            if api_addr.is_empty() {
                None
            } else {
                Some(api_addr)
            },
        )
        .await;
    let status = api.cluster_status().await.ok();
    let nodes = api
        .cluster_nodes()
        .await
        .map(|r| r.nodes)
        .unwrap_or_default();
    match result {
        Ok(op) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            status.as_ref(),
            &nodes,
            Some(&op.message),
            None,
        )),
        Err(e) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            status.as_ref(),
            &nodes,
            None,
            Some(&e.user_message()),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct RemoveNodeForm {
    node_id: String,
}

async fn cluster_remove_node(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<RemoveNodeForm>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let result = api.remove_cluster_node(form.node_id.trim()).await;
    let status = api.cluster_status().await.ok();
    let nodes = api
        .cluster_nodes()
        .await
        .map(|r| r.nodes)
        .unwrap_or_default();
    match result {
        Ok(op) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            status.as_ref(),
            &nodes,
            Some(&op.message),
            None,
        )),
        Err(e) => Html(html::cluster_page(
            &conn,
            health.as_ref(),
            status.as_ref(),
            &nodes,
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn backups_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.list_backups().await {
        Ok(list) => Html(html::backups_page(
            &conn,
            health.as_ref(),
            &list,
            None,
            None,
        )),
        Err(e) => Html(html::backups_page(
            &conn,
            health.as_ref(),
            &[],
            None,
            Some(&e.user_message()),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct CreateBackupForm {
    #[serde(default = "default_full")]
    backup_type: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    verify: Option<String>,
}

fn default_full() -> String {
    "full".into()
}

async fn backups_create(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<CreateBackupForm>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let verify = form.verify.as_deref() == Some("true");
    let desc = form.description.trim();
    let result = api
        .create_backup(
            form.backup_type.trim(),
            if desc.is_empty() { None } else { Some(desc) },
            verify,
        )
        .await;
    let list = api.list_backups().await.unwrap_or_default();
    match result {
        Ok(b) => Html(html::backups_page(
            &conn,
            health.as_ref(),
            &list,
            Some(&format!("Created backup {}", b.id)),
            None,
        )),
        Err(e) => Html(html::backups_page(
            &conn,
            health.as_ref(),
            &list,
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn backups_verify(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let result = api.verify_backup(&id).await;
    let list = api.list_backups().await.unwrap_or_default();
    match result {
        Ok(v) => {
            let msg = format!(
                "Backup {} verify: {}",
                v.backup_id,
                if v.valid { "valid" } else { "invalid" }
            );
            Html(html::backups_page(
                &conn,
                health.as_ref(),
                &list,
                Some(&msg),
                None,
            ))
        }
        Err(e) => Html(html::backups_page(
            &conn,
            health.as_ref(),
            &list,
            None,
            Some(&e.user_message()),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct RestoreBackupForm {
    target_path: String,
    #[serde(default)]
    overwrite: Option<String>,
}

async fn backups_restore(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<String>,
    Form(form): Form<RestoreBackupForm>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let overwrite = form.overwrite.as_deref() == Some("true");
    let result = api
        .restore_backup(&id, form.target_path.trim(), overwrite)
        .await;
    let list = api.list_backups().await.unwrap_or_default();
    match result {
        Ok(r) => Html(html::backups_page(
            &conn,
            health.as_ref(),
            &list,
            Some(&format!(
                "Restored {} → {} ({})",
                r.backup_id, r.target_path, r.status
            )),
            None,
        )),
        Err(e) => Html(html::backups_page(
            &conn,
            health.as_ref(),
            &list,
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn auth_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.list_api_keys().await {
        Ok(list) => Html(html::auth_page(
            &conn,
            health.as_ref(),
            &list.keys,
            None,
            None,
            None,
        )),
        Err(e) => Html(html::auth_page(
            &conn,
            health.as_ref(),
            &[],
            None,
            None,
            Some(&e.user_message()),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct CreateKeyForm {
    name: String,
    #[serde(default)]
    environment: String,
    #[serde(default)]
    permissions: String,
    #[serde(default)]
    description: String,
}

async fn auth_create_key(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<CreateKeyForm>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let perms: Option<Vec<String>> = {
        let p = form.permissions.trim();
        if p.is_empty() {
            None
        } else {
            Some(
                p.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
            )
        }
    };
    let desc = form.description.trim();
    let env = form.environment.trim();
    let req = CreateKeyRequest {
        name: form.name.trim().to_string(),
        environment: if env.is_empty() {
            None
        } else {
            Some(env.to_string())
        },
        permissions: perms,
        description: if desc.is_empty() {
            None
        } else {
            Some(desc.to_string())
        },
        rate_limit_rpm: None,
        rate_limit_rpd: None,
        expires_in_days: None,
    };
    let result = api.create_api_key(&req).await;
    let keys = api
        .list_api_keys()
        .await
        .map(|l| l.keys)
        .unwrap_or_default();
    match result {
        Ok(created) => Html(html::auth_page(
            &conn,
            health.as_ref(),
            &keys,
            Some(&created),
            Some("API key created."),
            None,
        )),
        Err(e) => Html(html::auth_page(
            &conn,
            health.as_ref(),
            &keys,
            None,
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn auth_revoke_key(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let result = api.revoke_api_key(&id).await;
    let keys = api
        .list_api_keys()
        .await
        .map(|l| l.keys)
        .unwrap_or_default();
    match result {
        Ok(()) => Html(html::auth_page(
            &conn,
            health.as_ref(),
            &keys,
            None,
            Some(&format!("Revoked key {id}")),
            None,
        )),
        Err(e) => Html(html::auth_page(
            &conn,
            health.as_ref(),
            &keys,
            None,
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn jobs_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.list_jobs(Some(50)).await {
        Ok(jobs) => Html(html::jobs_page(&conn, health.as_ref(), &jobs, None)),
        Err(e) => Html(html::jobs_page(
            &conn,
            health.as_ref(),
            &[],
            Some(&e.user_message()),
        )),
    }
}

async fn metrics_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.metrics_text().await {
        Ok(text) => Html(html::metrics_page(
            &conn,
            health.as_ref(),
            Some(&text),
            None,
        )),
        Err(e) => Html(html::metrics_page(
            &conn,
            health.as_ref(),
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn config_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.get_llm_config().await {
        Ok(cfg) => Html(html::config_page(&conn, health.as_ref(), Some(&cfg), None)),
        Err(e) => Html(html::config_page(
            &conn,
            health.as_ref(),
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn plugins_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.list_plugins().await {
        Ok(list) => Html(html::plugins_page(
            &conn,
            health.as_ref(),
            &list.plugins,
            Some(list.enabled),
            None,
        )),
        Err(e) => Html(html::plugins_page(
            &conn,
            health.as_ref(),
            &[],
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn deploy_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    Html(html::deploy_page(&conn, health.as_ref()))
}

async fn connect_get(State(_state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &_state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    Html(html::connect_page(&conn, health.as_ref(), None))
}

#[derive(Debug, Deserialize)]
struct ConnectForm {
    api_url: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    clear_api_key: Option<String>,
}

async fn connect_post(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Form(form): Form<ConnectForm>,
) -> Response {
    let existing_conn = conn_from(&jar, &state);
    let api_url = match validate_webui_api_url(&form.api_url, &state.default_api_url) {
        Ok(u) => u,
        Err(msg) => {
            let body = html::connect_page(&existing_conn, None, None);
            let with_err = body.replacen(
                "<p class=\"page-sub\">",
                &format!("{}<p class=\"page-sub\">", html::flash_error(&msg)),
                1,
            );
            return (StatusCode::BAD_REQUEST, Html(with_err)).into_response();
        }
    };

    let secure = is_https_request(&headers);
    let mut jar = jar;
    jar = jar.add(
        Cookie::build(("rdb_api_url", api_url.clone()))
            .path("/")
            .http_only(true)
            .same_site(SameSite::Strict)
            .secure(secure)
            .build(),
    );

    let clear_requested = form.clear_api_key.as_deref().is_some_and(|v| !v.is_empty());
    let submitted_key = form.api_key.trim().to_string();
    let effective_key = if clear_requested {
        jar = jar.remove(Cookie::from("rdb_api_key"));
        None
    } else if !submitted_key.is_empty() {
        jar = jar.add(
            Cookie::build(("rdb_api_key", submitted_key.clone()))
                .path("/")
                .http_only(true)
                .same_site(SameSite::Strict)
                .secure(secure)
                .build(),
        );
        Some(submitted_key)
    } else {
        existing_conn.api_key
    };

    let conn = ConnectionConfig {
        api_url,
        api_key: effective_key,
    };
    let api = ReasonDbApi::new(conn.clone());
    match api.health().await {
        Ok(h) => {
            let body = html::connect_page(
                &conn,
                Some(&h),
                Some("Connection saved and health check passed."),
            );
            (jar, Html(body)).into_response()
        }
        Err(e) => {
            let body = html::connect_page(&conn, None, None);
            let with_err = body.replacen(
                "<p class=\"page-sub\">",
                &format!(
                    "{}<p class=\"page-sub\">",
                    html::flash_error(&e.user_message())
                ),
                1,
            );
            (jar, Html(with_err)).into_response()
        }
    }
}

async fn tables_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.list_tables().await {
        Ok(list) => Html(html::tables_page(
            &conn,
            health.as_ref(),
            &list.tables,
            None,
            None,
        )),
        Err(e) => Html(html::tables_page(
            &conn,
            health.as_ref(),
            &[],
            None,
            Some(&e.user_message()),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct CreateTableForm {
    name: String,
    #[serde(default)]
    description: String,
}

async fn tables_post(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<CreateTableForm>,
) -> Response {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let desc = form.description.trim();
    match api
        .create_table(
            form.name.trim(),
            if desc.is_empty() { None } else { Some(desc) },
        )
        .await
    {
        Ok(t) => Redirect::to(&format!("/tables/{}", t.id)).into_response(),
        Err(e) => {
            let tables = api
                .list_tables()
                .await
                .map(|l| l.tables)
                .unwrap_or_default();
            Html(html::tables_page(
                &conn,
                health.as_ref(),
                &tables,
                None,
                Some(&e.user_message()),
            ))
            .into_response()
        }
    }
}

async fn table_detail(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(table_id): Path<String>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let table = api.get_table(&table_id).await;
    let docs = api.get_table_documents(&table_id, Some(100), Some(0)).await;
    match (table, docs) {
        (Ok(t), Ok(d)) => Html(html::table_detail_page(
            &conn,
            health.as_ref(),
            &t.id,
            &t.name,
            &d.documents,
            None,
        )),
        (Err(e), _) | (_, Err(e)) => Html(html::table_detail_page(
            &conn,
            health.as_ref(),
            &table_id,
            &table_id,
            &[],
            Some(&e.user_message()),
        )),
    }
}

async fn document_detail(
    State(state): State<AppState>,
    jar: CookieJar,
    Path(document_id): Path<String>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let doc = api.get_document(&document_id).await;
    let nodes = api.get_document_nodes(&document_id).await;
    let tree = api.get_document_tree(&document_id).await.ok();
    match (doc, nodes) {
        (Ok(d), Ok(n)) => Html(html::document_page(
            &conn,
            health.as_ref(),
            &d,
            &n,
            tree.as_ref(),
            None,
        )),
        (Err(e), _) => {
            let dummy = crate::api::DocumentDetail {
                id: document_id.clone(),
                title: document_id.clone(),
                root_node_id: None,
                total_nodes: 0,
                max_depth: 0,
                source_path: None,
                mime_type: None,
                file_size: None,
                created_at: None,
                updated_at: None,
            };
            Html(html::document_page(
                &conn,
                health.as_ref(),
                &dummy,
                &[],
                None,
                Some(&e.user_message()),
            ))
        }
        (Ok(d), Err(e)) => Html(html::document_page(
            &conn,
            health.as_ref(),
            &d,
            &[],
            tree.as_ref(),
            Some(&e.user_message()),
        )),
    }
}

#[derive(Debug, Deserialize)]
struct IngestQuery {
    #[serde(default)]
    table: String,
}

async fn ingest_get(
    State(state): State<AppState>,
    jar: CookieJar,
    Query(q): Query<IngestQuery>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let tables = api
        .list_tables()
        .await
        .map(|l| l.tables)
        .unwrap_or_default();
    Html(html::ingest_page(
        &conn,
        health.as_ref(),
        &tables,
        &q.table,
        None,
        None,
    ))
}

#[derive(Debug, Deserialize)]
struct IngestForm {
    table: String,
    title: String,
    content: String,
    #[serde(default)]
    chunk_strategy: String,
    #[serde(default)]
    generate_summaries: Option<String>,
}

async fn ingest_post(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<IngestForm>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    let tables = api
        .list_tables()
        .await
        .map(|l| l.tables)
        .unwrap_or_default();
    let generate = form.generate_summaries.as_deref() == Some("true");
    let chunk = if form.chunk_strategy.trim().is_empty() {
        "markdown_aware".to_string()
    } else {
        form.chunk_strategy.trim().to_string()
    };
    let req = IngestTextRequest {
        title: form.title.trim().to_string(),
        content: form.content,
        generate_summaries: Some(generate),
        chunk_strategy: Some(chunk),
        tags: None,
    };
    match api.ingest_text(form.table.trim(), &req).await {
        Ok(mut job) => {
            for _ in 0..40 {
                if matches!(
                    job.status.to_ascii_lowercase().as_str(),
                    "completed" | "failed"
                ) {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                if let Ok(updated) = api.get_job(&job.job_id).await {
                    job = updated;
                } else {
                    break;
                }
            }
            Html(html::ingest_page(
                &conn,
                health.as_ref(),
                &tables,
                form.table.trim(),
                Some(&job),
                None,
            ))
        }
        Err(e) => Html(html::ingest_page(
            &conn,
            health.as_ref(),
            &tables,
            form.table.trim(),
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn query_get(State(state): State<AppState>, jar: CookieJar) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    Html(html::query_page(
        &conn,
        health.as_ref(),
        "SELECT * FROM my_table SEARCH 'ReasonDB' LIMIT 5",
        None,
        None,
    ))
}

#[derive(Debug, Deserialize)]
struct QueryForm {
    query: String,
}

async fn query_post(
    State(state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<QueryForm>,
) -> impl IntoResponse {
    let conn = conn_from(&jar, &state);
    let api = ReasonDbApi::new(conn.clone());
    let health = health_opt(&api).await;
    match api.execute_query(&form.query).await {
        Ok(result) => Html(html::query_page(
            &conn,
            health.as_ref(),
            &form.query,
            Some(&result),
            None,
        )),
        Err(e) => Html(html::query_page(
            &conn,
            health.as_ref(),
            &form.query,
            None,
            Some(&e.user_message()),
        )),
    }
}

async fn static_file(Path(file): Path<String>) -> Response {
    match file.as_str() {
        "app.css" => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/css; charset=utf-8")],
            include_str!("../../static/app.css"),
        )
            .into_response(),
        "logo.svg" => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/svg+xml")],
            include_str!("../../static/logo.svg"),
        )
            .into_response(),
        "logo-aws.svg" => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/svg+xml")],
            include_str!("../../static/logo-aws.svg"),
        )
            .into_response(),
        "logo-gcp.svg" => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/svg+xml")],
            include_str!("../../static/logo-gcp.svg"),
        )
            .into_response(),
        "logo-azure.svg" => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/svg+xml")],
            include_str!("../../static/logo-azure.svg"),
        )
            .into_response(),
        "logo-white.png" => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/png")],
            include_bytes!("../../static/logo-white.png").as_slice(),
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::http::Request;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        AppState::new("http://127.0.0.1:4444".into(), None)
    }

    #[tokio::test]
    async fn deploy_route_renders() {
        let app = router().with_state(test_state());
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/deploy")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("Deploy to Cloud"));
        assert!(body.contains("brainfishai/reasondb:latest"));
        assert!(body.contains("cloudformation"));
    }

    #[tokio::test]
    async fn cluster_route_renders_without_api() {
        let app = router().with_state(test_state());
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/cluster")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("Cluster"));
        assert!(body.contains("Add node"));
    }

    #[tokio::test]
    async fn backups_and_auth_routes_render() {
        let app = router().with_state(test_state());
        for path in [
            "/backups", "/auth", "/jobs", "/metrics", "/config", "/plugins",
        ] {
            let response = app
                .clone()
                .oneshot(Request::builder().uri(path).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "path {path}");
        }
    }

    #[tokio::test]
    async fn query_route_renders() {
        let app = router().with_state(test_state());
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/query")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(body.contains("Run query"));
        assert!(body.contains("RQL"));
    }
}
