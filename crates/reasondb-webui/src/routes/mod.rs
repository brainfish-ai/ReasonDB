use axum::{
    extract::{Form, Path, Query, State},
    http::{header, StatusCode},
    response::{Html, IntoResponse, Redirect, Response},
    routing::get,
    Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar};
use serde::Deserialize;

use crate::api::{IngestTextRequest, ReasonDbApi};
use crate::html;
use crate::state::{AppState, ConnectionConfig};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/connect", get(connect_get).post(connect_post))
        .route("/tables", get(tables_get).post(tables_post))
        .route("/tables/{table_id}", get(table_detail))
        .route("/documents/{document_id}", get(document_detail))
        .route("/ingest", get(ingest_get).post(ingest_post))
        .route("/query", get(query_get).post(query_post))
        .route("/static/{file}", get(static_file))
        .route("/favicon.ico", get(favicon))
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
    ConnectionConfig::from_state_and_cookies(
        state,
        jar.get("rdb_api_url").map(|c| c.value().to_string()),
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
    Html(html::home_page(&conn, health.as_ref()))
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
}

async fn connect_post(
    State(_state): State<AppState>,
    jar: CookieJar,
    Form(form): Form<ConnectForm>,
) -> Response {
    let api_url = form.api_url.trim().trim_end_matches('/').to_string();
    let api_key = form.api_key.trim().to_string();
    let mut jar = jar;
    jar = jar.add(
        Cookie::build(("rdb_api_url", api_url.clone()))
            .path("/")
            .http_only(false)
            .build(),
    );
    if api_key.is_empty() {
        jar = jar.remove(Cookie::from("rdb_api_key"));
    } else {
        jar = jar.add(
            Cookie::build(("rdb_api_key", api_key.clone()))
                .path("/")
                .http_only(true)
                .build(),
        );
    }

    let conn = ConnectionConfig {
        api_url,
        api_key: if api_key.is_empty() {
            None
        } else {
            Some(api_key)
        },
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
            // Fabricate empty page with error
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
            // Poll briefly for completion so the UI shows a useful status.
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
        "logo-white.png" => (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "image/png")],
            include_bytes!("../../static/logo-white.png").as_slice(),
        )
            .into_response(),
        _ => StatusCode::NOT_FOUND.into_response(),
    }
}
