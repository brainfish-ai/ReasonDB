//! HTTP API latency/throughput benchmark for a live ReasonDB server.
//!
//! Does not require LLM API keys. Port of `scripts/bench_http.py`.

use anyhow::{bail, Context, Result};
use clap::Parser;
use reasondb_bench::{
    ensure_parent_dir, http_client, http_results_markdown, print_http_table, request, summarize,
    timed_loop, wait_job, EndpointStats,
};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Parser)]
#[command(
    name = "reasondb-bench-http",
    about = "HTTP API latency/throughput benchmark for a live ReasonDB server (no LLM keys required)"
)]
struct Args {
    /// ReasonDB base URL
    #[arg(long, env = "REASONDB_URL", default_value = "http://127.0.0.1:4444")]
    base_url: String,

    /// Timed-loop iterations for read endpoints
    #[arg(long, default_value_t = 50)]
    iterations: usize,

    /// Optional JSON report path
    #[arg(long, default_value = "")]
    json_out: String,

    /// Optional markdown table path (for orchestration scripts)
    #[arg(long, default_value = "")]
    markdown_out: String,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let base = args.base_url.trim_end_matches('/').to_string();
    let n = args.iterations;
    let client = http_client(60)?;

    let health = request(&client, "GET", &format!("{base}/health"), None)?;
    if health.status != 200 {
        bail!("health check failed ({}): {}", health.status, health.body);
    }

    let table_name = format!(
        "http_bench_{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
    );
    let create = request(
        &client,
        "POST",
        &format!("{base}/v1/tables"),
        Some(&json!({
            "name": table_name,
            "description": "HTTP benchmark table"
        })),
    )?;
    if !(create.status == 200 || create.status == 201) || !create.body.is_object() {
        bail!("create table failed ({}): {}", create.status, create.body);
    }
    let table_slug = create
        .body
        .get("slug")
        .and_then(|v| v.as_str())
        .unwrap_or(&table_name)
        .to_string();

    let mut doc_ids: Vec<String> = Vec::new();
    for i in 0..5 {
        let content = format!(
            "# HTTP Bench Doc {i}\n\n\
             ReasonDB stores documents in redb and indexes them with Tantivy BM25.\n\n\
             ## Details {i}\n\n\
             Tree traversal and hierarchical reasoning retrieve section {i}.\n"
        );
        let ingest = request(
            &client,
            "POST",
            &format!("{base}/v1/tables/{table_slug}/ingest/text"),
            Some(&json!({
                "title": format!("HTTP Bench Doc {i}"),
                "content": content,
                "generate_summaries": false,
                "chunk_strategy": "markdown_aware"
            })),
        )?;
        if !(200..300).contains(&ingest.status) || !ingest.body.is_object() {
            bail!("ingest failed ({}): {}", ingest.status, ingest.body);
        }
        let job_id = ingest
            .body
            .get("job_id")
            .and_then(|v| v.as_str())
            .context("ingest response missing job_id")?;
        let done = wait_job(&client, &base, job_id, Duration::from_secs(60))?;
        if !done
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .eq_ignore_ascii_case("completed")
        {
            bail!("ingest job failed: {done}");
        }
        if let Some(doc_id) = done.pointer("/result/document_id").and_then(|v| v.as_str()) {
            doc_ids.push(doc_id.to_string());
        }
    }

    if doc_ids.len() < 2 {
        bail!("expected at least 2 seeded documents");
    }

    let _ = request(
        &client,
        "POST",
        &format!("{base}/v1/relations"),
        Some(&json!({
            "from_document_id": doc_ids[0],
            "to_document_id": doc_ids[1],
            "relation_type": "related_to",
            "note": "http bench"
        })),
    )?;

    let mut results: Vec<EndpointStats> = Vec::new();

    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "GET",
                &format!("{base}/health"),
                None,
            )?))
        },
        n,
    );
    results.push(summarize("GET /health", &samples, ok, fail));

    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "GET",
                &format!("{base}/v1/tables"),
                None,
            )?))
        },
        n,
    );
    results.push(summarize("GET /v1/tables", &samples, ok, fail));

    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "GET",
                &format!("{base}/v1/documents"),
                None,
            )?))
        },
        n,
    );
    results.push(summarize("GET /v1/documents", &samples, ok, fail));

    let doc_id = doc_ids[0].clone();
    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "GET",
                &format!("{base}/v1/documents/{doc_id}/tree"),
                None,
            )?))
        },
        n,
    );
    results.push(summarize("GET /v1/documents/:id/tree", &samples, ok, fail));

    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "GET",
                &format!("{base}/v1/documents/{doc_id}/nodes"),
                None,
            )?))
        },
        n,
    );
    results.push(summarize("GET /v1/documents/:id/nodes", &samples, ok, fail));

    let table_slug_q = table_slug.clone();
    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "POST",
                &format!("{base}/v1/query"),
                Some(&json!({
                    "query": format!("SELECT * FROM {table_slug_q} SEARCH 'Tantivy BM25' LIMIT 5")
                })),
            )?))
        },
        n,
    );
    results.push(summarize("POST /v1/query SEARCH", &samples, ok, fail));

    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "GET",
                &format!("{base}/v1/documents/{doc_id}/relations"),
                None,
            )?))
        },
        n,
    );
    results.push(summarize(
        "GET /v1/documents/:id/relations",
        &samples,
        ok,
        fail,
    ));

    let ingest_iters = (n / 5).max(10);
    let table_slug_i = table_slug.clone();
    let (samples, ok, fail) = timed_loop(
        || {
            let body = json!({
                "title": format!("bench-{}", Instant::now().elapsed().as_nanos()),
                "content": "# Temp\n\nShort ingest for HTTP write latency.\n\n## A\n\nBody text.",
                "generate_summaries": false,
                "chunk_strategy": "markdown_aware"
            });
            let queued = request(
                &client,
                "POST",
                &format!("{base}/v1/tables/{table_slug_i}/ingest/text"),
                Some(&body),
            )?;
            if !(200..300).contains(&queued.status) || !queued.body.is_object() {
                return Ok((queued.status, queued.body, queued.elapsed_ms));
            }
            let job_id = queued
                .body
                .get("job_id")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let start = Instant::now();
            let done = wait_job(&client, &base, job_id, Duration::from_secs(60))?;
            let ms_total = queued.elapsed_ms + start.elapsed().as_secs_f64() * 1000.0;
            let st = if done
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .eq_ignore_ascii_case("completed")
            {
                200
            } else {
                500
            };
            Ok((st, done, ms_total))
        },
        ingest_iters,
    );
    results.push(summarize("POST ingest/text (complete)", &samples, ok, fail));

    let backup_iters = (n / 10).max(5);
    let (samples, ok, fail) = timed_loop(
        || {
            Ok(as_tuple(request(
                &client,
                "POST",
                &format!("{base}/v1/backup"),
                Some(&json!({
                    "backup_type": "full",
                    "description": "http-bench",
                    "verify": true
                })),
            )?))
        },
        backup_iters,
    );
    results.push(summarize("POST /v1/backup (verify)", &samples, ok, fail));

    let export_iters = (n / 10).max(5);
    let (samples, ok, fail) = timed_loop(
        || {
            let name = format!("bench_export_{}.json", Instant::now().elapsed().as_nanos());
            Ok(as_tuple(request(
                &client,
                "POST",
                &format!("{base}/v1/export"),
                Some(&json!({
                    "output_path": name,
                    "format": "json",
                    "include_nodes": true
                })),
            )?))
        },
        export_iters,
    );
    results.push(summarize("POST /v1/export", &samples, ok, fail));

    let report = json!({
        "base_url": base,
        "server_health": health.body,
        "iterations": n,
        "table": table_slug,
        "results": results,
    });

    println!("\nReasonDB HTTP API benchmark");
    println!("base_url={base}  iterations={n}");
    print_http_table(&results);

    if !args.json_out.is_empty() {
        let path = PathBuf::from(&args.json_out);
        ensure_parent_dir(&path)?;
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&report)?),
        )
        .with_context(|| format!("write {}", path.display()))?;
        println!("\nWrote {}", path.display());
    }

    if !args.markdown_out.is_empty() {
        let path = PathBuf::from(&args.markdown_out);
        ensure_parent_dir(&path)?;
        std::fs::write(&path, http_results_markdown(&results))
            .with_context(|| format!("write {}", path.display()))?;
        println!("Wrote {}", path.display());
    }

    if results.iter().any(|r| r.fail > 0) {
        std::process::exit(1);
    }
    Ok(())
}

fn as_tuple(resp: reasondb_bench::HttpResponse) -> (u16, Value, f64) {
    (resp.status, resp.body, resp.elapsed_ms)
}
