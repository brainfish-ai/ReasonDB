//! ReasonDB Rust web UI — Axum-served HTML console (no TypeScript/Vite).

use anyhow::Context;
use clap::Parser;
use tracing_subscriber::EnvFilter;

mod api;
mod html;
mod routes;
mod state;

use state::AppState;

#[derive(Debug, Parser)]
#[command(
    name = "reasondb-webui",
    about = "Rust-native web UI for ReasonDB (Axum + embedded HTML/CSS)"
)]
struct Args {
    /// Bind host
    #[arg(long, env = "REASONDB_UI_HOST", default_value = "127.0.0.1")]
    host: String,

    /// Bind port (defaults to 5173 to match the former Vite client)
    #[arg(long, env = "REASONDB_UI_PORT", default_value_t = 5173)]
    port: u16,

    /// ReasonDB API base URL
    #[arg(long, env = "REASONDB_URL", default_value = "http://127.0.0.1:4444")]
    api_url: String,

    /// Optional API key
    #[arg(long, env = "REASONDB_API_KEY", default_value = "")]
    api_key: String,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args = Args::parse();
    let api_key = if args.api_key.trim().is_empty() {
        None
    } else {
        Some(args.api_key.trim().to_string())
    };
    let state = AppState::new(args.api_url.clone(), api_key);
    let app = routes::router().with_state(state);

    let addr = format!("{}:{}", args.host, args.port);
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .with_context(|| format!("bind {addr}"))?;
    tracing::info!(
        "ReasonDB web UI listening on http://{addr} (API {})",
        args.api_url
    );
    axum::serve(listener, app).await.context("serve")?;
    Ok(())
}
