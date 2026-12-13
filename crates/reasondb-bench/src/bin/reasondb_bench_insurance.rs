//! ReasonDB RAG quality/latency benchmark for insurance documents.
//!
//! **Requires a configured live LLM provider.** Port of
//! `tutorials/data/insurance/benchmark.py`. Do not claim these numbers were
//! collected unless `REASONDB_LLM_API_KEY` (or equivalent) was present.

use anyhow::{Context, Result};
use clap::Parser;
use reasondb_bench::{ensure_parent_dir, http_client, index_p95, mean, median, request};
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

    /// Limit the number of main suite cases (for spend control).
    #[arg(long)]
    case_limit: Option<usize>,

    /// Skip the 5-query cross-reference `/v1/search` suite (REASON cases only).
    #[arg(long, default_value_t = false)]
    skip_xref: bool,
}

struct ReasonTest {
    category: &'static str,
    query: &'static str,
    min_results: usize,
    terms: &'static [&'static str],
}

struct CrossRefTest {
    query: &'static str,
    primary_terms: &'static [&'static str],
    crossref_terms: &'static [&'static str],
}

const TESTS: &[ReasonTest] = &[
    ReasonTest {
        category: "simple",
        query: "What is the waiting period for income protection?",
        min_results: 1,
        terms: &["waiting period", "wait"],
    },
    ReasonTest {
        category: "simple",
        query: "What is the maximum benefit amount for total and permanent disability?",
        min_results: 1,
        terms: &["benefit", "total", "permanent", "disab"],
    },
    ReasonTest {
        category: "specific",
        query: "What exclusions apply to income protection claims?",
        min_results: 1,
        terms: &["exclusion", "exclud"],
    },
    ReasonTest {
        category: "specific",
        query: "What are the premium rates or payment options for Priority Protection?",
        min_results: 1,
        terms: &["premium", "payment"],
    },
    ReasonTest {
        category: "multi-condition",
        query: "What happens to a claim if the insured person engages in a hazardous occupation or extreme sport?",
        min_results: 1,
        terms: &["dangerous", "activit", "exclusion"],
    },
    ReasonTest {
        category: "multi-condition",
        query: "Under what circumstances can the insurer cancel or alter a policy?",
        min_results: 1,
        terms: &["cancel", "terminat", "policy"],
    },
    ReasonTest {
        category: "comparative",
        query: "How do the income care plus policy and priority protection policy differ in their definition of disability?",
        min_results: 2,
        terms: &["disab", "definition"],
    },
    ReasonTest {
        category: "comparative",
        query: "What changes were made to the priority protection policy in the 2025 enhancement update?",
        min_results: 1,
        terms: &["change", "enhanc", "2025"],
    },
    ReasonTest {
        category: "multi-hop",
        query: "If a person has a pre-existing mental health condition and later files a disability claim, what exclusions and waiting periods apply?",
        min_results: 1,
        terms: &["mental", "pre-existing", "exclusion"],
    },
    ReasonTest {
        category: "multi-hop",
        query: "What benefit is payable if someone becomes permanently disabled due to an accident and cannot return to their own occupation?",
        min_results: 1,
        terms: &["accident", "permanent", "occupation", "benefit"],
    },
    ReasonTest {
        category: "synthesis",
        query: "List all the different types of insurance benefits available under the priority protection policies",
        min_results: 1,
        terms: &["benefit", "protection", "cover"],
    },
    ReasonTest {
        category: "synthesis",
        query: "What are the key differences between the incorporated by reference document and the main policy document?",
        min_results: 2,
        terms: &["incorporat", "reference", "policy"],
    },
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

fn content_of(doc: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(nodes) = doc.get("matched_nodes").and_then(|v| v.as_array()) {
        for node in nodes {
            if let Some(c) = node.get("content").and_then(|v| v.as_str()) {
                parts.push(c.to_string());
            }
        }
    }
    if parts.is_empty() {
        parts.push(doc.to_string());
    }
    parts.join(" ").to_lowercase()
}

fn check_terms(content: &str, terms: &[&str]) -> f64 {
    if terms.is_empty() {
        return 1.0;
    }
    let found = terms
        .iter()
        .filter(|t| content.contains(&t.to_lowercase()))
        .count();
    found as f64 / terms.len() as f64
}

fn main() -> Result<()> {
    let args = Args::parse();
    let base = args.base_url.trim_end_matches('/').to_string();
    let client = http_client(120)?;

    println!("{}", "=".repeat(72));
    println!("ReasonDB RAG Benchmark — Insurance Documents");
    println!("{}", "=".repeat(72));
    println!("NOTE: This harness requires a live LLM. Results are invalid without API keys.");
    println!(
        "{:<3} {:<16} {:>7} {:>8} {:>7}  Query",
        "#", "Category", "Time", "Results", "Terms"
    );
    println!("{}", "-".repeat(72));

    let mut results_by_cat: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut all_times = Vec::new();
    let mut all_term_scores = Vec::new();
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

    let suite: Vec<&ReasonTest> = match args.case_limit {
        Some(n) => TESTS.iter().take(n).collect(),
        None => TESTS.iter().collect(),
    };

    for (i, test) in suite.iter().enumerate() {
        let idx = i + 1;
        let rql = format!(
            "SELECT * FROM {} REASON '{}' LIMIT 5",
            args.table, test.query
        );
        let t0 = Instant::now();
        match request(
            &client,
            "POST",
            &format!("{base}/v1/query"),
            Some(&json!({ "query": rql })),
        ) {
            Ok(resp) if (200..300).contains(&resp.status) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let docs = resp
                    .body
                    .get("documents")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let n_results = docs.len();
                let all_content = docs.iter().map(content_of).collect::<Vec<_>>().join(" ");
                let term_score = check_terms(&all_content, test.terms);
                let pass = n_results >= test.min_results && term_score >= 0.5;
                let status = if pass { "✓" } else { "✗" };
                let qshort: String = test.query.chars().take(55).collect();
                println!(
                    "{idx:<3} {:<16} {elapsed:>6.1}s {n_results:>6}   {:>4.0}% {status}  {qshort}",
                    test.category,
                    term_score * 100.0
                );

                // Best-effort: pull usage from persisted trace when present.
                if let Some(tid) = resp.body.get("trace_id").and_then(|v| v.as_str()) {
                    let trace_url = format!("{base}/v1/tables/{}/traces/{tid}", args.table_id);
                    if let Ok(tr) = request(&client, "GET", &trace_url, None) {
                        if (200..300).contains(&tr.status) {
                            traces_fetched += 1;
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
                results_by_cat
                    .entry(test.category.to_string())
                    .or_default()
                    .push(json!({
                        "query": test.query,
                        "time": elapsed,
                        "results": n_results,
                        "term_score": term_score,
                        "pass": pass
                    }));
                if !pass {
                    failures.push((idx, test.query.to_string(), n_results, term_score));
                }
            }
            Ok(resp) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let qshort: String = test.query.chars().take(55).collect();
                println!(
                    "{idx:<3} {:<16} {elapsed:>6.1}s {:>6}   {:>5}  {qshort}",
                    test.category, "ERROR", "N/A"
                );
                eprintln!("  HTTP {}: {}", resp.status, resp.body);
                failures.push((idx, test.query.to_string(), 0, 0.0));
                all_times.push(elapsed);
                all_term_scores.push(0.0);
            }
            Err(err) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let qshort: String = test.query.chars().take(55).collect();
                println!(
                    "{idx:<3} {:<16} {elapsed:>6.1}s {:>6}   {:>5}  {qshort}",
                    test.category, "ERROR", "N/A"
                );
                eprintln!("  {err}");
                failures.push((idx, test.query.to_string(), 0, 0.0));
                all_times.push(elapsed);
                all_term_scores.push(0.0);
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

    println!("\nQUALITY SUMMARY");
    let passed = all_term_scores.iter().filter(|&&s| s >= 0.5).count();
    println!(
        "  Term recall  : {:.0}% avg",
        mean(&all_term_scores) * 100.0
    );
    let suite_len = suite.len().max(1);
    println!(
        "  Pass rate    : {}/{} queries ({:.0}%)",
        passed,
        suite.len(),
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

    println!("\n{}", "=".repeat(72));
    println!("COMPARISON vs TOP RAG BENCHMARKS (insurance/legal domain)");
    println!("{}", "-".repeat(72));
    let our_recall = mean(&all_term_scores);
    let our_latency = median(&all_times);
    println!(
        "  {:<30} {:>12} {:>12}",
        "Metric", "ReasonDB", "Typical RAG"
    );
    println!(
        "  {:<30} {:>11.0}% {:>12}",
        "Context recall (term match)",
        our_recall * 100.0,
        "60-75%"
    );
    println!(
        "  {:<30} {:>10.1}s {:>12}",
        "Median latency", our_latency, "15-45s"
    );
    println!(
        "  {:<30} {:>11.0}% {:>12}",
        "Pass rate",
        passed as f64 / suite_len as f64 * 100.0,
        "55-70%"
    );
    println!();
    println!("  Note: Typical RAG baselines use chunked retrieval (no tree structure).");
    println!("  ReasonDB uses BM25 node hits + LLM verification on semantically-indexed");
    println!("  tree nodes, which provides better precision on domain-specific corpora.");
    println!("{}", "=".repeat(72));

    // Cross-reference suite
    println!();
    println!("{}", "=".repeat(72));
    println!("CROSS-REFERENCE RETRIEVAL BENCHMARK");
    println!("Tests whether cross_ref_sections surface related content not in primary hits");
    println!("{}", "=".repeat(72));
    println!(
        "{:<3} {:>7} {:>5} {:>8} {:>8}  Query",
        "#", "Time", "Refs", "Primary", "w/Refs"
    );
    println!("{}", "-".repeat(72));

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
                let primary_score = check_terms(&primary_content, &all_terms);
                let combined_score = check_terms(&combined, &all_terms);
                xref_times.push(elapsed);
                xref_primary_scores.push(primary_score);
                xref_combined_scores.push(combined_score);
                if total_refs > 0 {
                    xref_with_refs += 1;
                }
                let gain = combined_score - primary_score;
                let gain_str = if gain > 0.0 {
                    format!("+{:.0}%", gain * 100.0)
                } else {
                    format!(" {:.0}%", gain * 100.0)
                };
                let qshort: String = test.query.chars().take(50).collect();
                println!(
                    "{idx:<3} {elapsed:>6.1}s {total_refs:>5}  {:>6.0}%  {:>6.0}% ({gain_str})  {qshort}",
                    primary_score * 100.0,
                    combined_score * 100.0
                );
            }
            Ok(resp) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let qshort: String = test.query.chars().take(50).collect();
                println!(
                    "{idx:<3} {elapsed:>6.1}s  {:>5}  {:>7}  {:>7}  {qshort}",
                    "ERR", "N/A", "N/A"
                );
                xref_failures.push((idx, test.query.to_string(), format!("HTTP {}", resp.status)));
                xref_times.push(elapsed);
                xref_primary_scores.push(0.0);
                xref_combined_scores.push(0.0);
            }
            Err(err) => {
                let elapsed = t0.elapsed().as_secs_f64();
                let qshort: String = test.query.chars().take(50).collect();
                println!(
                    "{idx:<3} {elapsed:>6.1}s  {:>5}  {:>7}  {:>7}  {qshort}",
                    "ERR", "N/A", "N/A"
                );
                xref_failures.push((idx, test.query.to_string(), err.to_string()));
                xref_times.push(elapsed);
                xref_primary_scores.push(0.0);
                xref_combined_scores.push(0.0);
            }
        }
    }

    println!("{}", "=".repeat(72));
    let avg_primary = mean(&xref_primary_scores);
    let avg_combined = mean(&xref_combined_scores);
    let avg_gain = avg_combined - avg_primary;
    println!("\nCROSS-REFERENCE SUMMARY");
    println!(
        "  Queries with ≥1 cross-ref : {}/{}",
        xref_with_refs,
        xref_suite.len()
    );
    println!("  Avg primary recall        : {:.0}%", avg_primary * 100.0);
    println!(
        "  Avg recall w/ cross-refs  : {:.0}%  ({:+.0}% gain)",
        avg_combined * 100.0,
        avg_gain * 100.0
    );
    println!("  Avg latency               : {:.1}s", mean(&xref_times));
    if !xref_failures.is_empty() {
        println!("\n  FAILURES:");
        for (idx, q, err) in &xref_failures {
            let qshort: String = q.chars().take(50).collect();
            println!("    [{idx}] {qshort}: {err}");
        }
    }
    println!("{}", "=".repeat(72));

    if !args.json_out.is_empty() {
        let path = PathBuf::from(&args.json_out);
        ensure_parent_dir(&path)?;
        let report = json!({
            "base_url": base,
            "table": args.table,
            "table_id": args.table_id,
            "requires_llm": true,
            "case_limit": args.case_limit,
            "reason_tests": results_by_cat,
            "avg_latency_s": mean(&all_times),
            "median_latency_s": median(&all_times),
            "p95_latency_s": index_p95(&all_times),
            "latency_p50_ms": median(&all_times) * 1000.0,
            "latency_p95_ms": index_p95(&all_times) * 1000.0,
            "term_recall_avg": mean(&all_term_scores),
            "accuracy": passed as f64 / suite_len as f64,
            "pass_rate": passed as f64 / suite_len as f64,
            "llm_calls": total_llm_calls,
            "input_tokens": total_input_tokens,
            "output_tokens": total_output_tokens,
            "estimated_cost_usd": if cost_samples > 0 { Some(total_estimated_cost) } else { None::<f64> },
            "traces_fetched": traces_fetched,
            "rerank_candidates": cascade_candidates,
            "rerank_escalated": cascade_escalated,
            "escalation_rate": if cascade_candidates > 0 { Some(cascade_escalated as f64 / cascade_candidates as f64) } else { None::<f64> },
            "escalation_rate_per_query_avg": if cascade_rates.is_empty() { None::<f64> } else { Some(mean(&cascade_rates)) },
            "passed": passed,
            "cases": suite.len(),
            "xref_avg_primary": avg_primary,
            "xref_avg_combined": avg_combined,
        });
        std::fs::write(
            &path,
            format!("{}\n", serde_json::to_string_pretty(&report)?),
        )
        .with_context(|| format!("write {}", path.display()))?;
        println!("\nWrote {}", path.display());
    }

    Ok(())
}
