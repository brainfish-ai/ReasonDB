//! ReasonDB RAG quality/latency benchmark for insurance documents.
//!
//! **Requires a configured live LLM provider.** Loads the reviewable eval at
//! `tutorials/data/insurance/eval/insurance_reason_eval.json` (68+ cases). The
//! original 12 harness cases remain as the `legacy: true` prefix.
//!
//! Do not claim these numbers were collected unless `REASONDB_LLM_API_KEY`
//! (or equivalent) was present.

use anyhow::{Context, Result};
use clap::Parser;
use reasondb_bench::{ensure_parent_dir, http_client, index_p95, mean, median, request};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

#[derive(Debug, Parser)]
#[command(
    name = "reasondb-bench-insurance",
    about = "Insurance RAG quality/latency benchmark (REQUIRES live LLM API keys)"
)]
struct Args {
    #[arg(long, env = "REASONDB_URL", default_value = "http://127.0.0.1:4444")]
    base_url: String,

    #[arg(long, default_value = "aia_insurance")]
    table: String,

    #[arg(long, default_value = "tbl_93301215")]
    table_id: String,

    #[arg(long, default_value = "")]
    json_out: String,

    /// Path to the reviewable eval JSON (default: tutorials/data/insurance/eval/...).
    #[arg(long, default_value = "")]
    eval_file: String,

    /// Only run the first 12 legacy cases (parity with the historical suite).
    #[arg(long, default_value_t = false)]
    legacy_only: bool,

    /// Limit the number of main suite cases (for spend control).
    #[arg(long)]
    case_limit: Option<usize>,

    /// Skip the 5-query cross-reference `/v1/search` suite (REASON cases only).
    #[arg(long, default_value_t = false)]
    skip_xref: bool,

    /// Optional cheap LLM-judge via the same Gateway/provider env as the server.
    #[arg(long, default_value_t = false)]
    judge: bool,

    /// Max retrieved docs considered for gold recall@k (default 5).
    #[arg(long, default_value_t = 5)]
    gold_k: usize,

    /// After the cold pass, run every REASON query a second time against the same server
    /// (warm decision/path caches) and report cold_* / warm_* latency and cache hits.
    /// The query-result cache stays bypassed (`nocache=true`) on both passes.
    #[arg(long, env = "REASONDB_BENCH_WARM_PASS", default_value_t = false)]
    warm_pass: bool,
}

/// Per-stage timing names, in `StageTimings` field order.
const STAGE_KEYS: [&str; 8] = [
    "bm25_ms",
    "rerank_ms",
    "llm_traversal_ms",
    "decisions_ms",
    "expansion_ms",
    "answer_ms",
    "ranking_ms",
    "structural_ms",
];

/// Aggregated `stage_timings` and `decisions` from query traces for one pass.
#[derive(Debug, Default)]
struct TraceTelemetry {
    stage_traces: u64,
    stage_sums: [u64; 8],
    decision_traces: u64,
    provider: Option<String>,
    model: Option<String>,
    cache_hits: u64,
    cache_misses: u64,
    path_cache_hits: u64,
    path_cache_misses: u64,
    calls: u64,
    input_tokens: u64,
    cost_usd: f64,
    cost_samples: u64,
    fallbacks: u64,
}

impl TraceTelemetry {
    /// Fold one trace into the aggregate and return its per-query `{stage_timings, decisions}` view.
    fn record(&mut self, trace: &Value) -> Value {
        let stage = trace.get("stage_timings").filter(|v| v.is_object());
        if let Some(st) = stage {
            self.stage_traces += 1;
            for (i, key) in STAGE_KEYS.iter().enumerate() {
                self.stage_sums[i] += st.get(*key).and_then(|v| v.as_u64()).unwrap_or(0);
            }
        }
        let dec = trace.get("decisions").filter(|v| v.is_object());
        if let Some(d) = dec {
            self.decision_traces += 1;
            let u = |k: &str| d.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
            self.cache_hits += u("cache_hits");
            self.cache_misses += u("cache_misses");
            self.path_cache_hits += u("path_cache_hits");
            self.path_cache_misses += u("path_cache_misses");
            self.calls += u("calls");
            self.input_tokens += u("input_tokens");
            if let Some(c) = d.get("estimated_cost_usd").and_then(|v| v.as_f64()) {
                self.cost_usd += c;
                self.cost_samples += 1;
            }
            if d.get("fallback_to_llm").and_then(|v| v.as_bool()) == Some(true) {
                self.fallbacks += 1;
            }
            if let Some(p) = d.get("provider").and_then(|v| v.as_str()) {
                self.provider.get_or_insert_with(|| p.to_string());
            }
            if let Some(m) = d.get("model").and_then(|v| v.as_str()) {
                self.model.get_or_insert_with(|| m.to_string());
            }
        }
        json!({ "stage_timings": stage, "decisions": dec })
    }

    fn avg_stage_json(&self) -> Value {
        if self.stage_traces == 0 {
            return Value::Null;
        }
        let mut m = serde_json::Map::new();
        for (i, key) in STAGE_KEYS.iter().enumerate() {
            m.insert(
                (*key).to_string(),
                json!(self.stage_sums[i] as f64 / self.stage_traces as f64),
            );
        }
        Value::Object(m)
    }

    fn decisions_json(&self) -> Value {
        if self.decision_traces == 0 {
            return Value::Null;
        }
        let lookups = self.cache_hits + self.cache_misses;
        let path_lookups = self.path_cache_hits + self.path_cache_misses;
        json!({
            "provider": self.provider,
            "model": self.model,
            "traces": self.decision_traces,
            "cache_hits": self.cache_hits,
            "cache_misses": self.cache_misses,
            "cache_hit_rate": if lookups > 0 { Some(self.cache_hits as f64 / lookups as f64) } else { None },
            "path_cache_hits": self.path_cache_hits,
            "path_cache_misses": self.path_cache_misses,
            "path_cache_hit_rate": if path_lookups > 0 { Some(self.path_cache_hits as f64 / path_lookups as f64) } else { None },
            "calls": self.calls,
            "input_tokens": self.input_tokens,
            "estimated_cost_usd": if self.cost_samples > 0 { Some(self.cost_usd) } else { None },
            "fallback_to_llm_queries": self.fallbacks,
        })
    }
}

fn fetch_trace(
    client: &reqwest::blocking::Client,
    base: &str,
    table_id: &str,
    query_body: &Value,
) -> Option<Value> {
    let tid = query_body.get("trace_id").and_then(|v| v.as_str())?;
    let url = format!("{base}/v1/tables/{table_id}/traces/{tid}");
    let tr = request(client, "GET", &url, None).ok()?;
    (200..300).contains(&tr.status).then_some(tr.body)
}

fn reason_rql(table: &str, query: &str) -> String {
    format!(
        "SELECT * FROM {} REASON '{}' LIMIT 5",
        table,
        query.replace('\\', "\\\\").replace('\'', "\\'")
    )
}

#[derive(Debug, Deserialize)]
struct EvalFile {
    cases: Vec<EvalCase>,
}

#[derive(Debug, Clone, Deserialize)]
struct EvalCase {
    id: String,
    category: String,
    query: String,
    #[serde(default = "default_min_results")]
    min_results: usize,
    #[serde(default)]
    terms: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    legacy: bool,
    #[serde(default)]
    expect_abstain: bool,
    #[serde(default)]
    gold_sources: Vec<GoldSource>,
    #[serde(default)]
    judge_rubric: Option<String>,
}

fn default_min_results() -> usize {
    1
}

#[derive(Debug, Clone, Deserialize)]
struct GoldSource {
    doc_slug: String,
    #[serde(default)]
    section_path: Vec<String>,
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

struct CrossRefTest {
    query: &'static str,
    primary_terms: &'static [&'static str],
    crossref_terms: &'static [&'static str],
}

/// Embedded legacy 12-case suite — kept in sync with eval JSON `legacy-*` prefix.
const LEGACY_TESTS: &[(&str, &str, usize, &[&str])] = &[
    (
        "simple",
        "What is the waiting period for income protection?",
        1,
        &["waiting period", "wait"],
    ),
    (
        "simple",
        "What is the maximum benefit amount for total and permanent disability?",
        1,
        &["benefit", "total", "permanent", "disab"],
    ),
    (
        "specific",
        "What exclusions apply to income protection claims?",
        1,
        &["exclusion", "exclud"],
    ),
    (
        "specific",
        "What are the premium rates or payment options for Priority Protection?",
        1,
        &["premium", "payment"],
    ),
    (
        "multi-condition",
        "What happens to a claim if the insured person engages in a hazardous occupation or extreme sport?",
        1,
        &["dangerous", "activit", "exclusion"],
    ),
    (
        "multi-condition",
        "Under what circumstances can the insurer cancel or alter a policy?",
        1,
        &["cancel", "terminat", "policy"],
    ),
    (
        "comparative",
        "How do the income care plus policy and priority protection policy differ in their definition of disability?",
        2,
        &["disab", "definition"],
    ),
    (
        "comparative",
        "What changes were made to the priority protection policy in the 2025 enhancement update?",
        1,
        &["change", "enhanc", "2025"],
    ),
    (
        "multi-hop",
        "If a person has a pre-existing mental health condition and later files a disability claim, what exclusions and waiting periods apply?",
        1,
        &["mental", "pre-existing", "exclusion"],
    ),
    (
        "multi-hop",
        "What benefit is payable if someone becomes permanently disabled due to an accident and cannot return to their own occupation?",
        1,
        &["accident", "permanent", "occupation", "benefit"],
    ),
    (
        "synthesis",
        "List all the different types of insurance benefits available under the priority protection policies",
        1,
        &["benefit", "protection", "cover"],
    ),
    (
        "synthesis",
        "What are the key differences between the incorporated by reference document and the main policy document?",
        2,
        &["incorporat", "reference", "policy"],
    ),
];

const CROSSREF_TESTS: &[CrossRefTest] = &[
    CrossRefTest {
        query: "What waiting period conditions apply to the super continuance monthly benefit?",
        primary_terms: &["super continuance", "monthly benefit"],
        crossref_terms: &["waiting period", "policy schedule"],
    },
    CrossRefTest {
        query: "What are the total disability benefit payment conditions and how is income defined?",
        primary_terms: &["total disab", "benefit"],
        crossref_terms: &["pre-disability income", "definition"],
    },
    CrossRefTest {
        query: "What restrictions apply after the expiry date of a policy for income protection claims?",
        primary_terms: &["expiry", "income protection"],
        crossref_terms: &["claim", "benefit"],
    },
    CrossRefTest {
        query: "What is the recurrent disability benefit and how does it relate to the waiting period?",
        primary_terms: &["recurrent disab"],
        crossref_terms: &["waiting period", "total disab"],
    },
    CrossRefTest {
        query: "Under the unemployment benefit, what policy schedule conditions must be met?",
        primary_terms: &["unemploy"],
        crossref_terms: &["policy schedule", "waiting period"],
    },
];

fn default_eval_path() -> PathBuf {
    // Prefer repo-relative path from CWD; fall back to nested tutorials path.
    let primary = PathBuf::from("tutorials/data/insurance/eval/insurance_reason_eval.json");
    if primary.exists() {
        return primary;
    }
    let alt = PathBuf::from("eval/insurance_reason_eval.json");
    if alt.exists() {
        alt
    } else {
        primary
    }
}

fn load_cases(args: &Args) -> Result<Vec<EvalCase>> {
    if args.legacy_only {
        return Ok(legacy_cases());
    }
    let path = if args.eval_file.is_empty() {
        default_eval_path()
    } else {
        PathBuf::from(&args.eval_file)
    };
    if path.exists() {
        let raw = std::fs::read_to_string(&path)
            .with_context(|| format!("read eval file {}", path.display()))?;
        let file: EvalFile = serde_json::from_str(&raw)
            .with_context(|| format!("parse eval file {}", path.display()))?;
        Ok(file.cases)
    } else {
        eprintln!(
            "WARN: eval file {} not found; falling back to embedded legacy 12 cases",
            path.display()
        );
        Ok(legacy_cases())
    }
}

fn legacy_cases() -> Vec<EvalCase> {
    LEGACY_TESTS
        .iter()
        .enumerate()
        .map(|(i, (cat, q, min, terms))| EvalCase {
            id: format!("legacy-{:02}", i + 1),
            category: (*cat).to_string(),
            query: (*q).to_string(),
            min_results: *min,
            terms: terms.iter().map(|t| (*t).to_string()).collect(),
            legacy: true,
            expect_abstain: false,
            gold_sources: Vec::new(),
            judge_rubric: None,
        })
        .collect()
}

fn content_of(doc: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(nodes) = doc.get("matched_nodes").and_then(|v| v.as_array()) {
        for node in nodes {
            if let Some(c) = node.get("content").and_then(|v| v.as_str()) {
                parts.push(c.to_string());
            }
            if let Some(t) = node.get("title").and_then(|v| v.as_str()) {
                parts.push(t.to_string());
            }
            if let Some(path) = node.get("path").and_then(|v| v.as_array()) {
                for p in path {
                    if let Some(s) = p.as_str() {
                        parts.push(s.to_string());
                    }
                }
            }
        }
    }
    if let Some(t) = doc.get("title").and_then(|v| v.as_str()) {
        parts.push(t.to_string());
    }
    if parts.is_empty() {
        parts.push(doc.to_string());
    }
    parts.join(" ").to_lowercase()
}

fn check_terms(content: &str, terms: &[String]) -> f64 {
    if terms.is_empty() {
        return 1.0;
    }
    let found = terms
        .iter()
        .filter(|t| content.contains(&t.to_lowercase()))
        .count();
    found as f64 / terms.len() as f64
}

fn check_terms_static(content: &str, terms: &[&str]) -> f64 {
    let owned: Vec<String> = terms.iter().map(|t| (*t).to_string()).collect();
    check_terms(content, &owned)
}

/// Gold recall@k: fraction of gold sources that have at least one section-path
/// segment matching a retrieved node path/title (or slug hint in the doc title).
fn gold_recall_at_k(docs: &[Value], gold: &[GoldSource], k: usize) -> f64 {
    if gold.is_empty() {
        return 1.0;
    }
    let top: Vec<&Value> = docs.iter().take(k).collect();
    let mut hit = 0usize;
    for g in gold {
        let slug_hint = g.doc_slug.replace('-', " ").to_lowercase();
        let matched = top.iter().any(|doc| {
            let title = doc
                .get("title")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let slug_ok = slug_hint
                .split_whitespace()
                .any(|w| w.len() > 3 && title.contains(w))
                || title.contains(&g.doc_slug.to_lowercase());
            let path_blob = content_of(doc);
            let path_ok = g.section_path.iter().any(|seg| {
                let s = seg.to_lowercase();
                !s.is_empty() && path_blob.contains(&s)
            });
            // Prefer section match; slug alone is a weak signal.
            path_ok || (slug_ok && g.section_path.is_empty())
        });
        if matched {
            hit += 1;
        }
    }
    hit as f64 / gold.len() as f64
}

fn cheap_llm_judge(
    client: &reqwest::blocking::Client,
    query: &str,
    evidence: &str,
    rubric: &str,
) -> Option<f64> {
    let key = std::env::var("AI_GATEWAY_API_KEY")
        .or_else(|_| std::env::var("VERCEL_TEAM_TOKEN"))
        .or_else(|_| std::env::var("REASONDB_LLM_API_KEY"))
        .ok()?;
    let model = std::env::var("REASONDB_MODEL").unwrap_or_else(|_| "openai/gpt-6-luna".into());
    let base = std::env::var("REASONDB_JUDGE_BASE_URL")
        .unwrap_or_else(|_| "https://ai-gateway.vercel.sh/v1".into());
    let prompt = format!(
        "Score 0.0-1.0 whether the evidence answers the query per the rubric. Reply with ONLY a number.\nQuery: {query}\nRubric: {rubric}\nEvidence:\n{}",
        evidence.chars().take(2500).collect::<String>()
    );
    let body = json!({
        "model": model,
        "messages": [{"role": "user", "content": prompt}],
        "max_tokens": 1024,
        "temperature": 0
    });
    let mut req = client.post(format!("{}/chat/completions", base.trim_end_matches('/')));
    req = req.header("authorization", format!("Bearer {key}"));
    req = req.header("content-type", "application/json");
    let resp = req.json(&body).send().ok()?;
    let v: Value = resp.json().ok()?;
    let text = v
        .pointer("/choices/0/message/content")
        .and_then(|c| c.as_str())
        .unwrap_or("");
    text.split_whitespace().find_map(|tok| {
        tok.trim_matches(|c: char| !c.is_ascii_digit() && c != '.')
            .parse()
            .ok()
    })
}

fn main() -> Result<()> {
    let args = Args::parse();
    let base = args.base_url.trim_end_matches('/').to_string();
    let client = http_client(120)?;

    let mut cases = load_cases(&args)?;
    if let Some(n) = args.case_limit {
        cases.truncate(n);
    }

    println!("{}", "=".repeat(72));
    println!("ReasonDB RAG Benchmark — Insurance Documents");
    println!("{}", "=".repeat(72));
    println!("NOTE: This harness requires a live LLM. Results are invalid without API keys.");
    println!("Cache: every REASON request sets nocache=true (bypass query-result cache).");
    println!(
        "Cases: {} (legacy_only={}, judge={})",
        cases.len(),
        args.legacy_only,
        args.judge
    );
    println!(
        "{:<3} {:<16} {:>7} {:>8} {:>7} {:>7} {:>5}  Query",
        "#", "Category", "Time", "Results", "Terms", "Gold@k", "Abs"
    );
    println!("{}", "-".repeat(72));

    let mut results_by_cat: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut all_times = Vec::new();
    let mut all_term_scores = Vec::new();
    let mut all_gold_scores = Vec::new();
    let mut all_judge_scores = Vec::new();
    let mut abstain_correct = 0usize;
    let mut abstain_total = 0usize;
    let mut failures: Vec<(usize, String, usize, f64)> = Vec::new();

    let mut total_input_tokens = 0u64;
    let mut total_output_tokens = 0u64;
    let mut total_llm_calls = 0u64;
    let mut total_estimated_cost = 0.0f64;
    let mut cost_samples = 0u64;
    let mut cascade_candidates = 0u64;
    let mut cascade_escalated = 0u64;
    let mut cascade_rates: Vec<f64> = Vec::new();
    let mut traces_fetched = 0u64;
    let mut cache_hits = 0u64;
    let mut tr_expanded = 0u64;
    let mut tr_suff_checked = 0u64;
    let mut tr_retried = 0u64;
    let mut tr_suff_abstained = 0u64;
    let mut cold_telemetry = TraceTelemetry::default();

    for (i, test) in cases.iter().enumerate() {
        let idx = i + 1;
        let rql = reason_rql(&args.table, &test.query);
        let t0 = Instant::now();
        match request(
            &client,
            "POST",
            &format!("{base}/v1/query"),
            Some(&json!({ "query": rql, "nocache": true })),
        ) {
            Ok(resp) if (200..300).contains(&resp.status) => {
                let elapsed = t0.elapsed().as_secs_f64();
                if resp
                    .body
                    .pointer("/stats/index_used")
                    .and_then(|v| v.as_str())
                    == Some("cache")
                {
                    cache_hits += 1;
                }
                let docs = resp
                    .body
                    .get("documents")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let n_results = docs.len();
                let abstained = resp
                    .body
                    .get("abstained")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
                    || n_results == 0;
                let all_content = docs.iter().map(content_of).collect::<Vec<_>>().join(" ");
                let term_score = if test.expect_abstain {
                    if abstained {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    check_terms(&all_content, &test.terms)
                };
                let gold_score = if test.expect_abstain {
                    if abstained {
                        1.0
                    } else {
                        0.0
                    }
                } else {
                    gold_recall_at_k(&docs, &test.gold_sources, args.gold_k)
                };

                if test.expect_abstain {
                    abstain_total += 1;
                    if abstained {
                        abstain_correct += 1;
                    }
                }

                let judge_score = if args.judge {
                    if test.expect_abstain {
                        Some(if abstained { 1.0 } else { 0.0 })
                    } else {
                        let rubric = test
                            .judge_rubric
                            .clone()
                            .unwrap_or_else(|| "Answer must be supported by the evidence.".into());
                        cheap_llm_judge(&client, &test.query, &all_content, &rubric)
                    }
                } else {
                    None
                };

                let pass = if test.expect_abstain {
                    abstained
                } else {
                    n_results >= test.min_results && term_score >= 0.5
                };
                let status = if pass { "✓" } else { "✗" };
                let qshort: String = test.query.chars().take(48).collect();
                println!(
                    "{idx:<3} {:<16} {elapsed:>6.1}s {n_results:>6}   {:>4.0}% {:>6.0}% {:>4} {status}  {qshort}",
                    test.category,
                    term_score * 100.0,
                    gold_score * 100.0,
                    if abstained { "Y" } else { "n" }
                );

                let mut trace_info = Value::Null;
                if let Some(tid) = resp.body.get("trace_id").and_then(|v| v.as_str()) {
                    let trace_url = format!("{base}/v1/tables/{}/traces/{tid}", args.table_id);
                    if let Ok(tr) = request(&client, "GET", &trace_url, None) {
                        if (200..300).contains(&tr.status) {
                            traces_fetched += 1;
                            let telemetry = cold_telemetry.record(&tr.body);
                            let ex = tr
                                .body
                                .pointer("/expansion/expanded")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            let sc = tr
                                .body
                                .pointer("/sufficiency/checked")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            let rt = tr
                                .body
                                .pointer("/sufficiency/retried")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            let sa = tr
                                .body
                                .pointer("/sufficiency/abstained")
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            tr_expanded += ex as u64;
                            tr_suff_checked += sc as u64;
                            tr_retried += rt as u64;
                            tr_suff_abstained += sa as u64;
                            trace_info = json!({
                                "expanded": ex, "sufficiency_checked": sc, "retried": rt, "suff_abstained": sa,
                                "llm_calls": tr.body.pointer("/llm_usage/calls").and_then(|v| v.as_u64()),
                                "expansion_reason": tr.body.pointer("/expansion/reason"),
                                "sufficiency_reason": tr.body.pointer("/sufficiency/reason"),
                                "stage_timings": telemetry["stage_timings"],
                                "decisions": telemetry["decisions"],
                            });
                            if let Some(c) = tr.body.get("rerank_cascade") {
                                if c.get("enabled").and_then(|v| v.as_bool()) == Some(true) {
                                    cascade_candidates +=
                                        c.get("candidates").and_then(|v| v.as_u64()).unwrap_or(0);
                                    cascade_escalated += c
                                        .get("escalated_to_llm")
                                        .and_then(|v| v.as_u64())
                                        .unwrap_or(0);
                                    if let Some(r) =
                                        c.get("escalation_rate").and_then(|v| v.as_f64())
                                    {
                                        cascade_rates.push(r);
                                    }
                                }
                            }
                            if let Some(u) = tr.body.get("llm_usage") {
                                total_input_tokens +=
                                    u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                                total_output_tokens +=
                                    u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                                total_llm_calls +=
                                    u.get("calls").and_then(|v| v.as_u64()).unwrap_or(0);
                                if let Some(c) =
                                    u.get("estimated_cost_usd").and_then(|v| v.as_f64())
                                {
                                    total_estimated_cost += c;
                                    cost_samples += 1;
                                }
                            }
                        }
                    }
                }

                all_times.push(elapsed);
                all_term_scores.push(term_score);
                all_gold_scores.push(gold_score);
                if let Some(j) = judge_score {
                    all_judge_scores.push(j);
                }
                results_by_cat
                    .entry(test.category.clone())
                    .or_default()
                    .push(json!({
                        "id": test.id,
                        "query": test.query,
                        "time": elapsed,
                        "results": n_results,
                        "term_score": term_score,
                        "gold_recall_at_k": gold_score,
                        "judge_score": judge_score,
                        "abstained": abstained,
                        "expect_abstain": test.expect_abstain,
                        "pass": pass,
                        "trace": trace_info
                    }));
                if !pass {
                    failures.push((idx, test.query.clone(), n_results, term_score));
                }
            }
            Ok(resp) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let qshort: String = test.query.chars().take(48).collect();
                println!(
                    "{idx:<3} {:<16} {elapsed:>6.1}s {:>6}   {:>5} {:>6} {:>4}  {qshort}",
                    test.category, "ERROR", "N/A", "N/A", "?"
                );
                eprintln!("  HTTP {}: {}", resp.status, resp.body);
                failures.push((idx, test.query.clone(), 0, 0.0));
                all_times.push(elapsed);
                all_term_scores.push(0.0);
                all_gold_scores.push(0.0);
            }
            Err(err) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let qshort: String = test.query.chars().take(48).collect();
                println!(
                    "{idx:<3} {:<16} {elapsed:>6.1}s {:>6}   {:>5} {:>6} {:>4}  {qshort}",
                    test.category, "ERROR", "N/A", "N/A", "?"
                );
                eprintln!("  {err}");
                failures.push((idx, test.query.clone(), 0, 0.0));
                all_times.push(elapsed);
                all_term_scores.push(0.0);
                all_gold_scores.push(0.0);
            }
        }
    }

    println!("{}", "=".repeat(72));
    println!("\nPERFORMANCE SUMMARY");
    println!("  Avg latency  : {:.1}s", mean(&all_times));
    println!("  Median       : {:.1}s", median(&all_times));
    println!("  P95          : {:.1}s", index_p95(&all_times));
    if !all_times.is_empty() {
        println!(
            "  Min / Max    : {:.1}s / {:.1}s",
            all_times.iter().cloned().fold(f64::INFINITY, f64::min),
            all_times.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
        );
    }
    println!("  Cache hits   : {cache_hits} (should be 0 with nocache=true)");

    println!("\nQUALITY SUMMARY");
    let passed = results_by_cat
        .values()
        .flatten()
        .filter(|x| x.get("pass").and_then(|v| v.as_bool()) == Some(true))
        .count();
    let suite_len = cases.len().max(1);
    println!(
        "  Term recall  : {:.0}% avg",
        mean(&all_term_scores) * 100.0
    );
    println!(
        "  Gold recall@{k}: {:.0}% avg",
        mean(&all_gold_scores) * 100.0,
        k = args.gold_k
    );
    if !all_judge_scores.is_empty() {
        println!(
            "  Judge score  : {:.0}% avg ({} scored)",
            mean(&all_judge_scores) * 100.0,
            all_judge_scores.len()
        );
    }
    if abstain_total > 0 {
        println!(
            "  Abstention   : {abstain_correct}/{abstain_total} ({:.0}%)",
            abstain_correct as f64 / abstain_total as f64 * 100.0
        );
    }
    println!(
        "  Pass rate    : {}/{} queries ({:.0}%)",
        passed,
        cases.len(),
        passed as f64 / suite_len as f64 * 100.0
    );
    if total_llm_calls > 0 || total_input_tokens > 0 {
        println!("\nTOKEN / COST SUMMARY (from query traces)");
        println!("  LLM calls     : {total_llm_calls}");
        println!("  Input tokens  : {total_input_tokens}");
        println!("  Output tokens : {total_output_tokens}");
        if cost_samples > 0 {
            println!("  Est. cost USD : {total_estimated_cost:.4}");
        }
    }

    println!("\nPER-CATEGORY BREAKDOWN");
    for (cat, items) in &results_by_cat {
        let times: Vec<f64> = items
            .iter()
            .filter_map(|x| x.get("time").and_then(|v| v.as_f64()))
            .collect();
        let scores: Vec<f64> = items
            .iter()
            .filter_map(|x| x.get("term_score").and_then(|v| v.as_f64()))
            .collect();
        let n_pass = items
            .iter()
            .filter(|x| x.get("pass").and_then(|v| v.as_bool()) == Some(true))
            .count();
        println!(
            "  {cat:<16}  avg={:.1}s  recall={:.0}%  pass={n_pass}/{}",
            mean(&times),
            mean(&scores) * 100.0,
            items.len()
        );
    }

    if !failures.is_empty() {
        println!("\nFAILED QUERIES");
        for (idx, q, n, s) in &failures {
            let qshort: String = q.chars().take(60).collect();
            println!(
                "  [{idx}] results={n} term_recall={:.0}%  {qshort}",
                s * 100.0
            );
        }
    }

    if cold_telemetry.stage_traces > 0 {
        println!("\nSTAGE TIMINGS (avg ms per query, cold pass)");
        let avg = cold_telemetry.avg_stage_json();
        for key in STAGE_KEYS {
            println!(
                "  {key:<18}: {:.1}",
                avg.get(key).and_then(|v| v.as_f64()).unwrap_or(0.0)
            );
        }
    }
    if cold_telemetry.decision_traces > 0 {
        println!(
            "\nDECISIONS (cold pass): provider={} model={} calls={} cache_hits={} cache_misses={} path_cache_hits={} fallback_to_llm={}",
            cold_telemetry.provider.as_deref().unwrap_or("?"),
            cold_telemetry.model.as_deref().unwrap_or("?"),
            cold_telemetry.calls,
            cold_telemetry.cache_hits,
            cold_telemetry.cache_misses,
            cold_telemetry.path_cache_hits,
            cold_telemetry.fallbacks
        );
    }

    // Warm pass: same server, same queries, decision/path caches already populated by the cold pass.
    // The query-result cache is still bypassed (nocache=true).
    let mut warm_times: Vec<f64> = Vec::new();
    let mut warm_telemetry = TraceTelemetry::default();
    let mut warm_result_cache_hits = 0u64;
    let mut warm_errors = 0u64;
    if args.warm_pass {
        println!();
        println!("{}", "=".repeat(72));
        println!("WARM PASS (same server, decision/path caches warm, nocache=true)");
        println!("{}", "=".repeat(72));
        for (i, test) in cases.iter().enumerate() {
            let rql = reason_rql(&args.table, &test.query);
            let t0 = Instant::now();
            match request(
                &client,
                "POST",
                &format!("{base}/v1/query"),
                Some(&json!({ "query": rql, "nocache": true })),
            ) {
                Ok(resp) if (200..300).contains(&resp.status) => {
                    let elapsed = t0.elapsed().as_secs_f64();
                    if resp
                        .body
                        .pointer("/stats/index_used")
                        .and_then(|v| v.as_str())
                        == Some("cache")
                    {
                        warm_result_cache_hits += 1;
                    }
                    if let Some(tr) = fetch_trace(&client, &base, &args.table_id, &resp.body) {
                        warm_telemetry.record(&tr);
                    }
                    warm_times.push(elapsed);
                    let qshort: String = test.query.chars().take(48).collect();
                    println!("{:<3} {elapsed:>6.1}s  {qshort}", i + 1);
                }
                _ => {
                    warm_errors += 1;
                    warm_times.push(t0.elapsed().as_secs_f64());
                }
            }
        }
        println!(
            "  Cold p50 / p95 : {:.1}s / {:.1}s",
            median(&all_times),
            index_p95(&all_times)
        );
        println!(
            "  Warm p50 / p95 : {:.1}s / {:.1}s ({} errors)",
            median(&warm_times),
            index_p95(&warm_times),
            warm_errors
        );
        println!(
            "  Warm decision cache hits / misses: {} / {}  (path cache {} / {})",
            warm_telemetry.cache_hits,
            warm_telemetry.cache_misses,
            warm_telemetry.path_cache_hits,
            warm_telemetry.path_cache_misses
        );
    }

    // Cross-reference suite
    println!();
    println!("{}", "=".repeat(72));
    println!("CROSS-REFERENCE RETRIEVAL BENCHMARK");
    println!("{}", "=".repeat(72));

    let mut xref_times = Vec::new();
    let mut xref_with_refs = 0usize;
    let mut xref_primary_scores = Vec::new();
    let mut xref_combined_scores = Vec::new();
    let mut xref_failures: Vec<(usize, String, String)> = Vec::new();

    let xref_suite: &[CrossRefTest] = if args.skip_xref { &[] } else { CROSSREF_TESTS };
    for (i, test) in xref_suite.iter().enumerate() {
        let idx = i + 1;
        let t0 = Instant::now();
        match request(
            &client,
            "POST",
            &format!("{base}/v1/search"),
            Some(&json!({
                "query": test.query,
                "table_id": args.table_id,
                "max_results": 5
            })),
        ) {
            Ok(resp) if (200..300).contains(&resp.status) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let results = resp
                    .body
                    .get("results")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let primary_content = results
                    .iter()
                    .map(|r| r.get("content").and_then(|v| v.as_str()).unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join(" ")
                    .to_lowercase();
                let crossref_content = results
                    .iter()
                    .flat_map(|r| {
                        r.get("cross_ref_sections")
                            .and_then(|v| v.as_array())
                            .cloned()
                            .unwrap_or_default()
                    })
                    .map(|ref_| {
                        ref_.get("content")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_lowercase()
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let total_refs: usize = results
                    .iter()
                    .map(|r| {
                        r.get("cross_ref_sections")
                            .and_then(|v| v.as_array())
                            .map(|a| a.len())
                            .unwrap_or(0)
                    })
                    .sum();
                let combined = format!("{primary_content} {crossref_content}");
                let mut all_terms = test.primary_terms.to_vec();
                all_terms.extend_from_slice(test.crossref_terms);
                let primary_score = check_terms_static(&primary_content, &all_terms);
                let combined_score = check_terms_static(&combined, &all_terms);
                xref_times.push(elapsed);
                xref_primary_scores.push(primary_score);
                xref_combined_scores.push(combined_score);
                if total_refs > 0 {
                    xref_with_refs += 1;
                }
                let qshort: String = test.query.chars().take(50).collect();
                println!(
                    "{idx:<3} {elapsed:>6.1}s refs={total_refs} primary={:.0}% combined={:.0}%  {qshort}",
                    primary_score * 100.0,
                    combined_score * 100.0
                );
            }
            Ok(resp) => {
                xref_failures.push((idx, test.query.to_string(), format!("HTTP {}", resp.status)));
                xref_times.push(t0.elapsed().as_secs_f64());
                xref_primary_scores.push(0.0);
                xref_combined_scores.push(0.0);
            }
            Err(err) => {
                xref_failures.push((idx, test.query.to_string(), err.to_string()));
                xref_times.push(t0.elapsed().as_secs_f64());
                xref_primary_scores.push(0.0);
                xref_combined_scores.push(0.0);
            }
        }
    }

    let avg_primary = mean(&xref_primary_scores);
    let avg_combined = mean(&xref_combined_scores);
    println!("\nCROSS-REFERENCE SUMMARY");
    println!(
        "  Queries with ≥1 cross-ref : {}/{}",
        xref_with_refs,
        xref_suite.len()
    );
    println!("  Avg primary recall        : {:.0}%", avg_primary * 100.0);
    println!("  Avg recall w/ cross-refs  : {:.0}%", avg_combined * 100.0);
    if !xref_failures.is_empty() {
        for (idx, q, err) in &xref_failures {
            println!("    [{idx}] {q}: {err}");
        }
    }

    if !args.json_out.is_empty() {
        let path = PathBuf::from(&args.json_out);
        ensure_parent_dir(&path)?;
        let mut report = json!({
            "base_url": base,
            "table": args.table,
            "table_id": args.table_id,
            "requires_llm": true,
            "nocache": true,
            "cache_hits": cache_hits,
            "case_limit": args.case_limit,
            "legacy_only": args.legacy_only,
            "judge_enabled": args.judge,
            "reason_tests": results_by_cat,
            "avg_latency_s": mean(&all_times),
            "median_latency_s": median(&all_times),
            "p95_latency_s": index_p95(&all_times),
            "latency_p50_ms": median(&all_times) * 1000.0,
            "latency_p95_ms": index_p95(&all_times) * 1000.0,
            "term_recall_avg": mean(&all_term_scores),
            "gold_recall_at_k_avg": mean(&all_gold_scores),
            "gold_k": args.gold_k,
            "judge_score_avg": if all_judge_scores.is_empty() { None::<f64> } else { Some(mean(&all_judge_scores)) },
            "abstention_accuracy": if abstain_total == 0 { None::<f64> } else { Some(abstain_correct as f64 / abstain_total as f64) },
            "abstain_correct": abstain_correct,
            "abstain_total": abstain_total,
            "accuracy": passed as f64 / suite_len as f64,
            "pass_rate": passed as f64 / suite_len as f64,
            "llm_calls": total_llm_calls,
            "input_tokens": total_input_tokens,
            "output_tokens": total_output_tokens,
            "estimated_cost_usd": if cost_samples > 0 { Some(total_estimated_cost) } else { None::<f64> },
            "traces_fetched": traces_fetched,
            "expanded_queries": tr_expanded,
            "sufficiency_checked_queries": tr_suff_checked,
            "retried_queries": tr_retried,
            "sufficiency_abstained_queries": tr_suff_abstained,
            "rerank_candidates": cascade_candidates,
            "rerank_escalated": cascade_escalated,
            "escalation_rate": if cascade_candidates > 0 { Some(cascade_escalated as f64 / cascade_candidates as f64) } else { None::<f64> },
            "escalation_rate_per_query_avg": if cascade_rates.is_empty() { None::<f64> } else { Some(mean(&cascade_rates)) },
            "passed": passed,
            "cases": cases.len(),
            "xref_avg_primary": avg_primary,
            "xref_avg_combined": avg_combined,
        });
        let telemetry_report = json!({
            "decision_provider": cold_telemetry.provider,
            "decision_model": cold_telemetry.model,
            "avg_stage_timings_ms": cold_telemetry.avg_stage_json(),
            "decisions": cold_telemetry.decisions_json(),
            "warm_pass": args.warm_pass,
            "cold_latency_p50_ms": median(&all_times) * 1000.0,
            "cold_latency_p95_ms": index_p95(&all_times) * 1000.0,
            "cold_decision_cache_hits": cold_telemetry.cache_hits,
            "cold_decision_cache_misses": cold_telemetry.cache_misses,
            "cold_path_cache_hits": cold_telemetry.path_cache_hits,
            "cold_path_cache_misses": cold_telemetry.path_cache_misses,
            "warm_latency_p50_ms": if args.warm_pass { Some(median(&warm_times) * 1000.0) } else { None },
            "warm_latency_p95_ms": if args.warm_pass { Some(index_p95(&warm_times) * 1000.0) } else { None },
            "warm_avg_latency_s": if args.warm_pass { Some(mean(&warm_times)) } else { None },
            "warm_decision_cache_hits": if args.warm_pass { Some(warm_telemetry.cache_hits) } else { None },
            "warm_decision_cache_misses": if args.warm_pass { Some(warm_telemetry.cache_misses) } else { None },
            "warm_path_cache_hits": if args.warm_pass { Some(warm_telemetry.path_cache_hits) } else { None },
            "warm_path_cache_misses": if args.warm_pass { Some(warm_telemetry.path_cache_misses) } else { None },
            "warm_result_cache_hits": if args.warm_pass { Some(warm_result_cache_hits) } else { None },
            "warm_errors": if args.warm_pass { Some(warm_errors) } else { None },
            "warm_avg_stage_timings_ms": if args.warm_pass { warm_telemetry.avg_stage_json() } else { Value::Null },
            "warm_decisions": if args.warm_pass { warm_telemetry.decisions_json() } else { Value::Null },
        });
        if let (Some(r), Some(t)) = (report.as_object_mut(), telemetry_report.as_object()) {
            r.extend(t.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&report)?),
        )
        .with_context(|| format!("write {}", path.display()))?;
        println!("\nWrote {}", path.display());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_suite_has_twelve_cases_including_case_five() {
        assert_eq!(LEGACY_TESTS.len(), 12);
        assert!(LEGACY_TESTS[4]
            .1
            .contains("hazardous occupation or extreme sport"));
        assert_eq!(LEGACY_TESTS[4].3, &["dangerous", "activit", "exclusion"]);
    }

    #[test]
    fn gold_recall_matches_section_path_in_content() {
        let docs = vec![json!({
            "title": "AIA Priority Protection Product Disclosure Statement (Nov 2025)",
            "matched_nodes": [{
                "title": "Exclusions",
                "content": "your participation in any occupation, sport or pastime",
                "path": ["Complimentary Interim Cover", "Exclusions"]
            }]
        })];
        let gold = vec![GoldSource {
            doc_slug: "priority-protection-pds-2025".into(),
            section_path: vec!["Exclusions".into()],
            note: None,
        }];
        assert!((gold_recall_at_k(&docs, &gold, 5) - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn trace_telemetry_aggregates_stage_timings_and_decisions() {
        let mut t = TraceTelemetry::default();
        t.record(&json!({
            "stage_timings": {"bm25_ms": 10, "decisions_ms": 100},
            "decisions": {"provider": "decisions", "model": "m", "cache_hits": 1, "cache_misses": 3,
                          "calls": 3, "input_tokens": 50, "estimated_cost_usd": 0.001, "fallback_to_llm": false}
        }));
        t.record(&json!({
            "stage_timings": {"bm25_ms": 30, "decisions_ms": 0},
            "decisions": {"provider": "decisions", "model": "m", "cache_hits": 3, "cache_misses": 1,
                          "calls": 1, "input_tokens": 10, "fallback_to_llm": true}
        }));
        t.record(&json!({}));
        let avg = t.avg_stage_json();
        assert_eq!(avg["bm25_ms"].as_f64(), Some(20.0));
        assert_eq!(avg["decisions_ms"].as_f64(), Some(50.0));
        let d = t.decisions_json();
        assert_eq!(d["cache_hits"], 4);
        assert_eq!(d["cache_hit_rate"].as_f64(), Some(0.5));
        assert_eq!(d["fallback_to_llm_queries"], 1);
        assert!(TraceTelemetry::default().decisions_json().is_null());
    }

    #[test]
    fn term_check_is_substring_based() {
        let score = check_terms(
            "dangerous activity exclusion applies",
            &["dangerous".into(), "activit".into(), "exclusion".into()],
        );
        assert!((score - 1.0).abs() < f64::EPSILON);
    }

    #[test]
    fn eval_json_parses_when_present() {
        let path = PathBuf::from("tutorials/data/insurance/eval/insurance_reason_eval.json");
        if !path.exists() {
            return;
        }
        let file: EvalFile = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert!(file.cases.len() >= 60);
        assert!(file.cases[..12].iter().all(|c| c.legacy));
        assert_eq!(
            file.cases[4].query,
            "What happens to a claim if the insured person engages in a hazardous occupation or extreme sport?"
        );
        let abstain = file.cases.iter().filter(|c| c.expect_abstain).count();
        assert!(abstain >= 8);
    }
}
