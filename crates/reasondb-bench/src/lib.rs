//! Shared helpers for ReasonDB HTTP / RAG / docs seed benchmarks.

use anyhow::{anyhow, bail, Context, Result};
use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

/// Default HTTP client with a generous timeout (LLM/RAG paths can be slow).
pub fn http_client(timeout_secs: u64) -> Result<Client> {
    Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .context("build HTTP client")
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Value,
    pub elapsed_ms: f64,
}

/// Perform an HTTP request and return status, JSON (or string) body, and latency in ms.
pub fn request(
    client: &Client,
    method: &str,
    url: &str,
    body: Option<&Value>,
) -> Result<HttpResponse> {
    let start = Instant::now();
    let mut builder = match method {
        "GET" => client.get(url),
        "POST" => client.post(url),
        "DELETE" => client.delete(url),
        "PUT" => client.put(url),
        "PATCH" => client.patch(url),
        other => bail!("unsupported HTTP method: {other}"),
    };
    builder = builder.header("Accept", "application/json");
    if let Some(b) = body {
        builder = builder.header("Content-Type", "application/json").json(b);
    }

    let response = builder.send();
    let elapsed_ms = start.elapsed().as_secs_f64() * 1000.0;

    match response {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let text = resp.text().unwrap_or_default();
            let body = parse_body(&text);
            Ok(HttpResponse {
                status,
                body,
                elapsed_ms,
            })
        }
        Err(err) => {
            // Mirror urllib: surface transport failures as non-2xx with message payload.
            if err.is_timeout() {
                Ok(HttpResponse {
                    status: 408,
                    body: Value::String(format!("timeout: {err}")),
                    elapsed_ms,
                })
            } else if let Some(status) = err.status() {
                Ok(HttpResponse {
                    status: status.as_u16(),
                    body: Value::String(err.to_string()),
                    elapsed_ms,
                })
            } else {
                Ok(HttpResponse {
                    status: 0,
                    body: Value::String(err.to_string()),
                    elapsed_ms,
                })
            }
        }
    }
}

fn parse_body(text: &str) -> Value {
    if text.is_empty() {
        return Value::Null;
    }
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_string()))
}

/// Linear-interpolation percentile matching `scripts/bench_http.py`.
pub fn percentile(values: &[f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut ordered = values.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if ordered.len() == 1 {
        return ordered[0];
    }
    let k = (ordered.len() - 1) as f64 * (p / 100.0);
    let f = k.floor() as usize;
    let c = (f + 1).min(ordered.len() - 1);
    if f == c {
        ordered[f]
    } else {
        ordered[f] + (ordered[c] - ordered[f]) * (k - f as f64)
    }
}

pub fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        0.0
    } else {
        values.iter().sum::<f64>() / values.len() as f64
    }
}

pub fn median(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut ordered = values.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = ordered.len() / 2;
    if ordered.len().is_multiple_of(2) {
        (ordered[mid - 1] + ordered[mid]) / 2.0
    } else {
        ordered[mid]
    }
}

/// Index-style p95 used by the insurance Python script: `sorted[int(n*0.95)]`.
pub fn index_p95(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    let mut ordered = values.to_vec();
    ordered.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let idx = ((ordered.len() as f64) * 0.95) as usize;
    ordered[idx.min(ordered.len() - 1)]
}

#[derive(Debug, Clone, Serialize)]
pub struct EndpointStats {
    pub name: String,
    pub ok: u32,
    pub fail: u32,
    pub n: u32,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub mean_ms: f64,
    pub qps: f64,
}

pub fn summarize(name: &str, samples_ms: &[f64], ok: u32, fail: u32) -> EndpointStats {
    let total = ok + fail;
    let elapsed_s = samples_ms.iter().sum::<f64>() / 1000.0;
    let qps = if elapsed_s > 0.0 {
        ok as f64 / elapsed_s
    } else {
        0.0
    };
    EndpointStats {
        name: name.to_string(),
        ok,
        fail,
        n: total,
        p50_ms: round3(percentile(samples_ms, 50.0)),
        p95_ms: round3(percentile(samples_ms, 95.0)),
        p99_ms: round3(percentile(samples_ms, 99.0)),
        mean_ms: round3(if samples_ms.is_empty() {
            0.0
        } else {
            mean(samples_ms)
        }),
        qps: (qps * 100.0).round() / 100.0,
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

pub fn timed_loop<F>(mut fn_: F, iterations: usize) -> (Vec<f64>, u32, u32)
where
    F: FnMut() -> Result<(u16, Value, f64)>,
{
    let mut samples = Vec::with_capacity(iterations);
    let mut ok = 0u32;
    let mut fail = 0u32;
    for _ in 0..iterations {
        match fn_() {
            Ok((status, _payload, ms)) => {
                samples.push(ms);
                if (200..300).contains(&status) {
                    ok += 1;
                } else {
                    fail += 1;
                }
            }
            Err(_) => {
                samples.push(0.0);
                fail += 1;
            }
        }
    }
    (samples, ok, fail)
}

/// Poll `/v1/jobs/{id}` until completed/failed or timeout.
pub fn wait_job(client: &Client, base: &str, job_id: &str, timeout: Duration) -> Result<Value> {
    let deadline = Instant::now() + timeout;
    let url = format!("{base}/v1/jobs/{job_id}");
    while Instant::now() < deadline {
        let resp = request(client, "GET", &url, None)?;
        if resp.status == 200 {
            if let Some(st) = resp.body.get("status").and_then(|v| v.as_str()) {
                let st = st.to_ascii_lowercase();
                if st == "completed" || st == "failed" {
                    return Ok(resp.body);
                }
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    Err(anyhow!("job {job_id} did not finish"))
}

/// Ensure parent directories exist for an output path (`.` when empty parent).
pub fn ensure_parent_dir(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("create parent dir {}", parent.display()))?;
        }
    }
    Ok(())
}

/// Print the HTTP bench ASCII table matching the Python script layout.
pub fn print_http_table(results: &[EndpointStats]) {
    println!(
        "{:<36} {:>8} {:>8} {:>8} {:>9} {:>8} {:>10}",
        "endpoint", "p50_ms", "p95_ms", "p99_ms", "mean_ms", "qps", "ok/fail"
    );
    println!("{}", "-".repeat(100));
    for row in results {
        println!(
            "{:<36} {:8.3} {:8.3} {:8.3} {:9.3} {:8.2} {}/{:>8}",
            row.name, row.p50_ms, row.p95_ms, row.p99_ms, row.mean_ms, row.qps, row.ok, row.fail
        );
    }
}

/// Markdown table for orchestration scripts (python-free).
pub fn http_results_markdown(results: &[EndpointStats]) -> String {
    let mut out = String::new();
    out.push_str("| Endpoint | p50 (ms) | p95 (ms) | p99 (ms) | mean (ms) | QPS | ok/fail |\n");
    out.push_str("|---|---:|---:|---:|---:|---:|---|\n");
    for row in results {
        let name = row.name.replace('|', "\\|");
        out.push_str(&format!(
            "| `{name}` | {} | {} | {} | {} | {} | {}/{} |\n",
            row.p50_ms, row.p95_ms, row.p99_ms, row.mean_ms, row.qps, row.ok, row.fail
        ));
    }
    out
}

/// Title-case a kebab/snake filename segment (seed-docs helper).
pub fn title_case_words(s: &str) -> String {
    s.split(|c: char| c == '-' || c == '_' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                None => String::new(),
                Some(f) => {
                    let upper = f.to_uppercase().collect::<String>();
                    format!("{upper}{}", chars.as_str())
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
