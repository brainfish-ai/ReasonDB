//! Blind-spot query suite against the seeded "ReasonDB Docs" table.
//! Port of `scripts/test-queries.sh` (sequential for simplicity; same catalog).

use anyhow::{bail, Context, Result};
use clap::Parser;
use reasondb_bench::{ensure_parent_dir, http_client, request};
use serde_json::json;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Parser)]
#[command(
    name = "reasondb-test-queries",
    about = "Run the ReasonDB docs blind-spot query catalog"
)]
struct Args {
    #[arg(long, env = "REASONDB_URL", default_value = "http://127.0.0.1:4444")]
    base_url: String,

    #[arg(long, default_value = "ReasonDB Docs")]
    table_name: String,

    #[arg(long, default_value = "reasondb_docs")]
    table_slug: String,

    #[arg(long, default_value = "scripts/results")]
    results_dir: PathBuf,
}

struct QueryDef {
    idx: &'static str,
    category: &'static str,
    label: &'static str,
    query: String,
    qtype: &'static str,
    expected_doc: &'static str,
}

fn catalog(table_slug: &str) -> Vec<QueryDef> {
    let t = table_slug;
    vec![
        QueryDef { idx: "A1", category: "A-Baseline", label: "What is ReasonDB", query: format!("SELECT * FROM {t} REASON 'What is ReasonDB and what problem does it solve?' LIMIT 3"), qtype: "REASON", expected_doc: "Index" },
        QueryDef { idx: "A2", category: "A-Baseline", label: "How ingestion works", query: format!("SELECT * FROM {t} REASON 'How does document ingestion work?' LIMIT 3"), qtype: "REASON", expected_doc: "Ingestion Guide" },
        QueryDef { idx: "A3", category: "A-Baseline", label: "RQL overview", query: format!("SELECT * FROM {t} REASON 'What is RQL and how do I write queries?' LIMIT 3"), qtype: "REASON", expected_doc: "Rql Guide" },
        QueryDef { idx: "A4", category: "A-Baseline", label: "Backup keyword search", query: format!("SELECT * FROM {t} SEARCH 'backup recovery' LIMIT 5"), qtype: "SEARCH", expected_doc: "Backup" },
        QueryDef { idx: "B1", category: "B-MidDepth", label: "Beam search in concepts", query: format!("SELECT * FROM {t} REASON 'What is beam search and how does it explore the document tree?' LIMIT 3"), qtype: "REASON", expected_doc: "Concepts" },
        QueryDef { idx: "B2", category: "B-MidDepth", label: "Raft consensus clustering", query: format!("SELECT * FROM {t} REASON 'How does Raft consensus work in ReasonDB clustering?' LIMIT 3"), qtype: "REASON", expected_doc: "Clustering" },
        QueryDef { idx: "B3", category: "B-MidDepth", label: "Relationship types", query: format!("SELECT * FROM {t} REASON 'What are the different document relationship types like references and supersedes?' LIMIT 3"), qtype: "REASON", expected_doc: "Relationships Guide" },
        QueryDef { idx: "B4", category: "B-MidDepth", label: "Export and import", query: format!("SELECT * FROM {t} REASON 'How do I export and import data for backups?' LIMIT 3"), qtype: "REASON", expected_doc: "Backup" },
        QueryDef { idx: "B5", category: "B-MidDepth", label: "Prometheus metrics", query: format!("SELECT * FROM {t} REASON 'What Prometheus metrics does ReasonDB expose for monitoring?' LIMIT 3"), qtype: "REASON", expected_doc: "Monitoring" },
        QueryDef { idx: "C1", category: "C-Deep", label: "Token bucket rate limiting", query: format!("SELECT * FROM {t} REASON 'What is the token bucket algorithm used for rate limiting?' LIMIT 3"), qtype: "REASON", expected_doc: "Rate Limiting|Errors|Introduction" },
        QueryDef { idx: "C2", category: "C-Deep", label: "Default port number", query: format!("SELECT * FROM {t} REASON 'What is the default server port number for ReasonDB?' LIMIT 3"), qtype: "REASON", expected_doc: "Configuration|Introduction|Quickstart" },
        QueryDef { idx: "C3", category: "C-Deep", label: "Rate limit error code", query: format!("SELECT * FROM {t} REASON 'What HTTP error code is returned when rate limited?' LIMIT 3"), qtype: "REASON", expected_doc: "Errors|Introduction|Rate Limiting" },
        QueryDef { idx: "C4", category: "C-Deep", label: "API key format prefix", query: format!("SELECT * FROM {t} REASON 'What is the format of ReasonDB API keys and what prefix do they use?' LIMIT 3"), qtype: "REASON", expected_doc: "Authentication" },
        QueryDef { idx: "C5", category: "C-Deep", label: "Storage engine tech", query: format!("SELECT * FROM {t} REASON 'What Rust crates does ReasonDB use for storage and text indexing?' LIMIT 3"), qtype: "REASON", expected_doc: "Architecture" },
        QueryDef { idx: "D1", category: "D-Hybrid", label: "Token bucket + SEARCH", query: format!("SELECT * FROM {t} SEARCH 'token bucket' REASON 'How does rate limiting work?' LIMIT 3"), qtype: "SEARCH+REASON", expected_doc: "Rate Limiting" },
        QueryDef { idx: "D2", category: "D-Hybrid", label: "Port config + SEARCH", query: format!("SELECT * FROM {t} SEARCH 'port' REASON 'What is the default server port?' LIMIT 3"), qtype: "SEARCH+REASON", expected_doc: "Configuration" },
        QueryDef { idx: "D3", category: "D-Hybrid", label: "Error codes + SEARCH", query: format!("SELECT * FROM {t} SEARCH 'error code 429' REASON 'What happens when rate limited?' LIMIT 3"), qtype: "SEARCH+REASON", expected_doc: "Errors|Introduction|Rate Limiting" },
        QueryDef { idx: "D4", category: "D-Hybrid", label: "API key + SEARCH", query: format!("SELECT * FROM {t} SEARCH 'API key rdb_live' REASON 'What prefix do API keys use?' LIMIT 3"), qtype: "SEARCH+REASON", expected_doc: "Authentication" },
        QueryDef { idx: "D5", category: "D-Hybrid", label: "Storage crates + SEARCH", query: format!("SELECT * FROM {t} SEARCH 'redb tantivy' REASON 'What storage engine is used?' LIMIT 3"), qtype: "SEARCH+REASON", expected_doc: "Architecture" },
        QueryDef { idx: "E1", category: "E-Filtered", label: "Tutorial: legal contracts", query: format!("SELECT * FROM {t} WHERE tags CONTAINS ANY ('tutorial') REASON 'How do I search and analyze legal contracts?' LIMIT 3"), qtype: "WHERE+REASON", expected_doc: "Legal Search" },
        QueryDef { idx: "E2", category: "E-Filtered", label: "Guide: manage API keys", query: format!("SELECT * FROM {t} WHERE tags CONTAINS ANY ('guide') REASON 'How do I create and manage API keys?' LIMIT 3"), qtype: "WHERE+REASON", expected_doc: "Authentication" },
        QueryDef { idx: "E3", category: "E-Filtered", label: "Advanced: workspace crates", query: format!("SELECT * FROM {t} WHERE tags CONTAINS ANY ('advanced') REASON 'What crates make up the ReasonDB workspace?' LIMIT 3"), qtype: "WHERE+REASON", expected_doc: "Architecture" },
        QueryDef { idx: "E4", category: "E-Filtered", label: "Contract management", query: format!("SELECT * FROM {t} REASON 'How do I build a contract management system with document relationships?' LIMIT 3"), qtype: "REASON", expected_doc: "Document Relationships" },
        QueryDef { idx: "F1", category: "F-Edge", label: "Irrelevant question", query: format!("SELECT * FROM {t} REASON 'What is the meaning of life?' LIMIT 3"), qtype: "REASON", expected_doc: "*" },
        QueryDef { idx: "F2", category: "F-Edge", label: "Compound: monitoring stack", query: format!("SELECT * FROM {t} REASON 'How do I set up Prometheus monitoring with Grafana dashboards and alerting?' LIMIT 3"), qtype: "REASON", expected_doc: "Monitoring" },
        QueryDef { idx: "F3", category: "F-Edge", label: "Plugin dev with SEARCH", query: format!("SELECT * FROM {t} SEARCH 'plugin python extractor' REASON 'How do I write a Python extractor plugin?' LIMIT 3"), qtype: "SEARCH+REASON", expected_doc: "Plugins Development" },
        QueryDef { idx: "F4", category: "F-Edge", label: "SEARCH vs REASON difference", query: format!("SELECT * FROM {t} REASON 'What are the differences between SEARCH and REASON queries in RQL?' LIMIT 3"), qtype: "REASON", expected_doc: "Concepts|Rql Guide|Rql Basics|Search Guide" },
    ]
}

fn title_matches(titles: &[String], expected: &str) -> bool {
    if expected == "*" {
        return true;
    }
    for alt in expected.split('|') {
        let alt_l = alt.to_ascii_lowercase();
        if titles
            .iter()
            .any(|t| t.to_ascii_lowercase().contains(&alt_l))
        {
            return true;
        }
    }
    false
}

fn main() -> Result<()> {
    let args = Args::parse();
    let base = args.base_url.trim_end_matches('/').to_string();
    let client = http_client(180)?;

    println!("\nReasonDB Docs — Blind Spot Test Suite");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");

    let health = request(&client, "GET", &format!("{base}/health"), None)?;
    if health.status != 200 {
        bail!("Server is not running at {base}");
    }

    let tables = request(&client, "GET", &format!("{base}/v1/tables"), None)?;
    let table_id = tables
        .body
        .get("tables")
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .find(|t| t.get("name").and_then(|v| v.as_str()) == Some(args.table_name.as_str()))
        .and_then(|t| t.get("id").and_then(|v| v.as_str()).map(str::to_string))
        .with_context(|| {
            format!(
                "Table \"{}\" not found. Run reasondb-seed-docs first.",
                args.table_name
            )
        })?;
    println!("✓ Using table {} ({table_id})", args.table_name);

    let queries = catalog(&args.table_slug);
    println!("✓ Running {} queries ...\n", queries.len());

    let wall_start = Instant::now();
    let mut pass_count = 0usize;
    let mut summary_rows = Vec::new();
    let mut detail_md = String::new();
    let mut current_cat = String::new();

    for q in &queries {
        if q.category != current_cat {
            current_cat = q.category.to_string();
            println!("── {} ──\n", q.category);
        }

        let resp = request(
            &client,
            "POST",
            &format!("{base}/v1/query"),
            Some(&json!({ "query": q.query })),
        )?;

        if resp.status != 200 {
            let err = resp
                .body
                .get("message")
                .or_else(|| resp.body.get("error"))
                .map(|v| v.to_string())
                .unwrap_or_else(|| resp.body.to_string());
            println!("┌──────────────────────────────────────────────────────────");
            println!("│ [{}] {}  [ERR]", q.category, q.label);
            println!("│ {}", q.query);
            println!("│ HTTP {} — {err}", resp.status);
            println!("└──────────────────────────────────────────────────────────\n");
            summary_rows.push(format!(
                "| {} | {} | {} | — | — | {} | ❌ ERR |",
                q.idx, q.label, q.qtype, q.expected_doc
            ));
            detail_md.push_str(&format!(
                "\n### {}. [{}] {}\n\n```sql\n{}\n```\n\n**Expected:** {}\n\n> **Error:** HTTP {} — {err}\n\n",
                q.idx, q.category, q.label, q.query, q.expected_doc, resp.status
            ));
            continue;
        }

        let docs = resp
            .body
            .get("documents")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        let doc_count = resp
            .body
            .get("total_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(docs.len() as u64);
        let exec_time = resp
            .body
            .get("execution_time_ms")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "?".into());
        let titles: Vec<String> = docs
            .iter()
            .filter_map(|d| d.get("title").and_then(|v| v.as_str()).map(str::to_string))
            .collect();
        let pass = if doc_count == 0 && q.expected_doc != "*" {
            false
        } else {
            title_matches(&titles, q.expected_doc)
        };
        if pass {
            pass_count += 1;
        }
        let pass_label = if pass { "PASS" } else { "MISS" };
        let pass_icon = if pass { "✅" } else { "❌" };

        println!("┌──────────────────────────────────────────────────────────");
        println!("│ [{}] {}  [{pass_label}]", q.category, q.label);
        println!("│ {}", q.query);
        println!(
            "│ {doc_count} results in {exec_time}ms  (expected: {})",
            q.expected_doc
        );
        for title in titles.iter().take(2) {
            println!("│   📄 {title}");
        }
        println!("└──────────────────────────────────────────────────────────\n");

        summary_rows.push(format!(
            "| {} | {} | {} | {doc_count} | {exec_time}ms | {} | {pass_icon} |",
            q.idx, q.label, q.qtype, q.expected_doc
        ));
        detail_md.push_str(&format!(
            "\n### {}. [{}] {}\n\n```sql\n{}\n```\n\n**Expected:** {} | **Result:** {pass_icon} {pass_label} ({doc_count} results, {exec_time}ms)\n\n",
            q.idx, q.category, q.label, q.query, q.expected_doc
        ));
    }

    let wall = wall_start.elapsed().as_secs();
    let total = queries.len();
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");
    println!("  Score: {pass_count}/{total}");
    println!("  Wall time: {wall}s\n");

    let timestamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let report_path = args
        .results_dir
        .join(format!("test-results-{timestamp}.md"));
    ensure_parent_dir(&report_path)?;

    let mut report = String::new();
    report.push_str("# ReasonDB Docs — Blind Spot Test Results\n\n");
    report.push_str(&format!("## Score: {pass_count} / {total}\n\n"));
    report.push_str("| | |\n|---|---|\n");
    report.push_str(&format!(
        "| **Date** | {} |\n",
        chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
    ));
    report.push_str(&format!("| **Server** | `{base}` |\n"));
    report.push_str(&format!(
        "| **Table** | {} (`{table_id}`) |\n",
        args.table_name
    ));
    report.push_str(&format!("| **Total wall time** | {wall}s |\n"));
    report.push_str(&format!("| **Queries** | {total} |\n"));
    report.push_str(&format!("| **Passed** | {pass_count} |\n"));
    report.push_str(&format!(
        "| **Missed** | {} |\n\n---\n\n## Summary\n\n",
        total - pass_count
    ));
    report.push_str("| # | Query | Type | Results | Time | Expected Doc | Pass |\n");
    report.push_str("|---|-------|------|---------|------|-------------|------|\n");
    for row in &summary_rows {
        report.push_str(row);
        report.push('\n');
    }
    report.push_str("\n---\n\n## Details\n");
    report.push_str(&detail_md);
    report.push_str(&format!(
        "\n---\n\n*Generated by `reasondb-test-queries` — score {pass_count}/{total}, wall time {wall}s*\n"
    ));
    std::fs::write(&report_path, report)?;
    println!("✓ Report saved to {}\n", report_path.display());

    Ok(())
}
