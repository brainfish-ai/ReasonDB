//! One-shot CPU latency + RSS probe for the local reranker (60 candidates).
//!
//! ```bash
//! RUSTC_WRAPPER="" cargo run -p reasondb-core --example rerank_cpu_probe --features reranker --release
//! ```

use std::time::Instant;

use reasondb_core::{configured_reranker_model, shared_reranker, RerankCandidate};

fn rss_kb() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb);
        }
    }
    None
}

fn main() {
    let model = configured_reranker_model();
    println!("model={}", model.as_str());
    println!("download_hint={}", model.download_size_hint());

    let before = rss_kb();
    let load_t0 = Instant::now();
    let reranker = shared_reranker();
    let load_ms = load_t0.elapsed().as_secs_f64() * 1000.0;
    let after_load = rss_kb();

    let query = "waiting period for income protection disability benefits";
    let candidates: Vec<RerankCandidate> = (0..60)
        .map(|i| RerankCandidate {
            id: format!("n{i}"),
            text: format!(
                "Section {i}: insurance policy language about waiting periods, \
                 income protection, total and permanent disability, exclusions, \
                 premium rates, and claim procedures. Token {i}."
            ),
        })
        .collect();

    // Warm-up
    let _ = reranker.score(query, &candidates);

    let mut times_ms = Vec::with_capacity(7);
    for _ in 0..7 {
        let t0 = Instant::now();
        let scores = reranker.score(query, &candidates);
        times_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(scores.len(), 60);
    }
    times_ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = times_ms[times_ms.len() / 2];
    let after_score = rss_kb();

    println!("load_ms={load_ms:.1}");
    println!("candidates=60");
    println!("latency_p50_ms={p50:.1}");
    println!(
        "latency_samples_ms={}",
        times_ms
            .iter()
            .map(|t| format!("{t:.1}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    if let Some(b) = before {
        println!("rss_before_mb={:.1}", b as f64 / 1024.0);
    }
    if let Some(a) = after_load {
        println!("rss_after_load_mb={:.1}", a as f64 / 1024.0);
    }
    if let Some(a) = after_score {
        println!("rss_after_score_mb={:.1}", a as f64 / 1024.0);
    }
}
