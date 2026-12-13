//! Seed ReasonDB documentation (.mdx) into a fresh "ReasonDB Docs" table.
//! Port of `scripts/seed-docs.sh`.

use anyhow::{bail, Context, Result};
use clap::Parser;
use reasondb_bench::{http_client, request, title_case_words};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use walkdir::WalkDir;

#[derive(Debug, Parser)]
#[command(
    name = "reasondb-seed-docs",
    about = "Seed docs/**/*.mdx into ReasonDB"
)]
struct Args {
    #[arg(long, env = "REASONDB_URL", default_value = "http://127.0.0.1:4444")]
    base_url: String,

    #[arg(long, default_value = "docs")]
    docs_dir: PathBuf,

    #[arg(long, default_value = "ReasonDB Docs")]
    table_name: String,

    #[arg(long, default_value_t = 2)]
    poll_interval_secs: u64,

    #[arg(long, default_value_t = 120)]
    max_poll_attempts: u32,
}

fn derive_title(filepath: &Path) -> String {
    let filename = filepath
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled");
    let dir_name = filepath
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let base = title_case_words(filename);
    match dir_name {
        "guides" => format!("{base} Guide"),
        "tutorials" => format!("{base} Tutorial"),
        "api-reference" => format!("{base} API Reference"),
        "advanced" => format!("{base} Advanced"),
        _ => base,
    }
}

fn derive_tags(filepath: &Path) -> Vec<&'static str> {
    let dir_name = filepath
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|s| s.to_str())
        .unwrap_or("");
    match dir_name {
        "guides" => vec!["guide"],
        "tutorials" => vec!["tutorial"],
        "api-reference" => vec!["api-reference"],
        "advanced" => vec!["advanced"],
        _ => vec!["overview"],
    }
}

fn find_existing_table(
    client: &reqwest::blocking::Client,
    base: &str,
    name: &str,
) -> Result<Option<String>> {
    let resp = request(client, "GET", &format!("{base}/v1/tables"), None)?;
    if resp.status != 200 {
        bail!("list tables failed ({}): {}", resp.status, resp.body);
    }
    let tables = resp
        .body
        .get("tables")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    for t in tables {
        if t.get("name").and_then(|v| v.as_str()) == Some(name) {
            if let Some(id) = t.get("id").and_then(|v| v.as_str()) {
                return Ok(Some(id.to_string()));
            }
        }
    }
    Ok(None)
}

fn main() -> Result<()> {
    let args = Args::parse();
    let base = args.base_url.trim_end_matches('/').to_string();
    let client = http_client(120)?;

    println!("\nReasonDB Docs Seeder");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━\n");

    let health = request(&client, "GET", &format!("{base}/health"), None)?;
    if health.status != 200 {
        bail!("Server is not running at {base}");
    }
    println!("✓ Server is healthy");

    if let Some(existing) = find_existing_table(&client, &base, &args.table_name)? {
        println!("Deleting existing table {existing} (cascade) ...");
        let del = request(
            &client,
            "DELETE",
            &format!("{base}/v1/tables/{existing}"),
            Some(&json!({ "cascade": true })),
        )?;
        if !(200..300).contains(&del.status) {
            bail!("delete table failed ({}): {}", del.status, del.body);
        }
        println!("✓ Old table deleted");
    }

    println!("Creating table {} ...", args.table_name);
    let created = request(
        &client,
        "POST",
        &format!("{base}/v1/tables"),
        Some(&json!({
            "name": args.table_name,
            "description": "ReasonDB documentation — auto-seeded from docs/"
        })),
    )?;
    if !(200..300).contains(&created.status) {
        bail!("create table failed ({}): {}", created.status, created.body);
    }
    let table_id = created
        .body
        .get("id")
        .and_then(|v| v.as_str())
        .context("missing table id")?
        .to_string();
    println!("✓ Created table {table_id}\n");

    let mut files: Vec<PathBuf> = WalkDir::new(&args.docs_dir)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| {
            e.path().extension().and_then(|x| x.to_str()) == Some("mdx")
                && !e
                    .path()
                    .components()
                    .any(|c| c.as_os_str() == "node_modules")
        })
        .map(|e| e.into_path())
        .collect();
    files.sort();

    if files.is_empty() {
        bail!("No .mdx files found in {}", args.docs_dir.display());
    }

    println!(
        "Ingesting {} docs into table {table_id} (batch) ...\n",
        files.len()
    );

    let mut documents = Vec::new();
    for filepath in &files {
        let title = derive_title(filepath);
        let tags = derive_tags(filepath);
        let content = std::fs::read_to_string(filepath)
            .with_context(|| format!("read {}", filepath.display()))?;
        println!("  → {title}");
        documents.push(json!({
            "title": title,
            "content": content,
            "tags": tags,
        }));
    }

    let payload = json!({
        "table_id": table_id,
        "documents": documents,
    });
    let batch = request(
        &client,
        "POST",
        &format!("{base}/v1/ingest/batch"),
        Some(&payload),
    )?;
    if !(200..300).contains(&batch.status) {
        bail!("batch ingest failed ({}): {}", batch.status, batch.body);
    }
    let job_ids: Vec<String> = batch
        .body
        .get("job_ids")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|v| v.as_str().map(str::to_string))
        .collect();
    let jobs_created = batch
        .body
        .get("jobs_created")
        .and_then(|v| v.as_u64())
        .unwrap_or(job_ids.len() as u64);
    println!("\n✓ Enqueued {jobs_created} jobs in a single request\n");

    let mut pending = job_ids.clone();
    let mut completed = 0u32;
    let mut failed = 0u32;
    let mut attempt = 0u32;
    let total = pending.len();
    println!("Polling {total} jobs ...");
    while !pending.is_empty() && attempt < args.max_poll_attempts {
        let mut next = Vec::new();
        for jid in &pending {
            let resp = request(&client, "GET", &format!("{base}/v1/jobs/{jid}"), None)?;
            let status = resp
                .body
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("unknown")
                .to_ascii_lowercase();
            match status.as_str() {
                "completed" => completed += 1,
                "failed" => {
                    failed += 1;
                    println!("  ✗ {jid} failed");
                }
                _ => next.push(jid.clone()),
            }
        }
        pending = next;
        print!("\r  {}/{} done", completed + failed, total);
        use std::io::Write;
        let _ = std::io::stdout().flush();
        if !pending.is_empty() {
            thread::sleep(Duration::from_secs(args.poll_interval_secs));
        }
        attempt += 1;
    }
    println!();
    if !pending.is_empty() {
        println!("  Warning: {} jobs timed out", pending.len());
    }

    let manifest_dir = PathBuf::from("scripts/results");
    std::fs::create_dir_all(&manifest_dir)?;
    let manifest_file = manifest_dir.join("seeded-titles.txt");
    let mut titles: Vec<String> = files.iter().map(|f| derive_title(f)).collect();
    titles.sort();
    std::fs::write(&manifest_file, format!("{}\n", titles.join("\n")))?;

    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("Done!");
    println!("  Table:     {} ({table_id})", args.table_name);
    println!("  Documents: {} ingested", job_ids.len());
    if failed > 0 {
        println!("  Failed:    {failed}");
    }
    println!("  Manifest:  {}", manifest_file.display());
    println!("\nRun queries:  cargo run -p reasondb-bench --bin reasondb-test-queries\n");

    Ok(())
}
