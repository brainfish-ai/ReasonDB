# ReasonDB Benchmark Suite

Reproducible local benchmarks for core storage, search, ingest, tree traversal, and the live HTTP API. **No paid LLM API keys are required** for the default suite. Traversal benches use `MockReasoner`; HTTP ingest uses `generate_summaries: false` and `chunk_strategy: markdown_aware`.

## Quick start

```bash
# Build release binaries (override sccache if it is not installed)
RUSTC_WRAPPER="" cargo build --release -p reasondb-cli -p reasondb-server -p reasondb-bench

# Start a local server with relaxed rate limits for HTTP benches
REASONDB_HOST=0.0.0.0 \
REASONDB_PORT=4444 \
REASONDB_PATH=/tmp/reasondb-bench/reasondb.redb \
REASONDB_CHUNK_STRATEGY=markdown_aware \
REASONDB_RATE_LIMIT_RPM=100000 \
REASONDB_RATE_LIMIT_RPH=1000000 \
REASONDB_RATE_LIMIT_BURST=10000 \
./target/release/reasondb serve --host 0.0.0.0 --port 4444 --db-path /tmp/reasondb-bench/reasondb.redb

# In another shell: run the full suite
./scripts/run_benchmarks.sh
```

Results are written under `benches/results/RESULTS-<timestamp>.md`.

## What is measured

| Workload | Harness | Notes |
|---|---|---|
| `redb` node get / batched `get_nodes_by_ids` / `get_children` / batched insert | Criterion (`reasondb-core`) | Synthetic 2k-leaf tree |
| Tantivy index bulk + search latency (p50/p95/p99 via Criterion samples) | Criterion (`reasondb-core`) | Deterministic local corpus |
| Tree / beam traversal throughput | Criterion (`reasondb-core`) | `MockReasoner` (no network LLM) |
| Markdown-aware chunking + ingest-and-store | Criterion (`reasondb-ingest`) | `IngestPipeline::without_llm()` |
| Live HTTP endpoint latency / QPS | `reasondb-bench-http` (Rust) | Health, tables, docs, tree, RQL `SEARCH`, relations, backup, export |

## Individual commands

```bash
# Core microbenchmarks
RUSTC_WRAPPER="" cargo bench -p reasondb-core --bench core_workloads

# Ingest / chunking
RUSTC_WRAPPER="" cargo bench -p reasondb-ingest --bench ingest_workloads

# HTTP only (server must already be running)
RUSTC_WRAPPER="" cargo run --release -p reasondb-bench --bin reasondb-bench-http -- \
  --base-url http://127.0.0.1:4444 --iterations 40 \
  --json-out benches/results/http.json \
  --markdown-out benches/results/http.md
```

Criterion also writes HTML reports under `target/criterion/*/report/index.html`.

## Interpreting output

### Criterion

Each benchmark prints a confidence interval for wall time, e.g.:

```text
tantivy_search/search_mixed_qps_proxy
                        time:   [12.3 µs 12.5 µs 12.8 µs]
```

- Prefer comparing the **middle** estimate across machines/commits.
- Throughput lines (`elem/s` or `bytes/s`) are Criterion’s derived rates for that benchmark’s configured element/byte count.
- Absolute numbers vary with CPU governor, noisy neighbors, and disk; treat same-machine before/after as the primary signal.

Approximate QPS for a search bench:

\[
\mathrm{QPS} \approx \frac{1}{\mathrm{mean\ latency\ (seconds)}}
\]

### HTTP harness

`reasondb-bench-http` prints a table with `p50_ms`, `p95_ms`, `p99_ms`, `mean_ms`, and `qps` (successful requests / total measured seconds for that endpoint loop). `ok/fail` must be all ok for a clean run.

Export paths are sandboxed to the server data directory (relative paths like `export.json`). Backup verification requires the checksum fix for multi-document snapshots.

## Optional live LLM quality benchmark

The insurance RAG harness is also Rust:

```bash
RUSTC_WRAPPER="" cargo run --release -p reasondb-bench --bin reasondb-bench-insurance -- \
  --base-url http://127.0.0.1:4444 \
  --table aia_insurance \
  --table-id tbl_93301215 \
  --case-limit 12 \
  --json-out benches/results/insurance.json
```

This measures **REASON** quality/latency and **does** require a configured LLM provider. Do not claim those numbers were collected unless `REASONDB_LLM_API_KEY` / `AI_GATEWAY_API_KEY` (or equivalent) was present for the run.

### Vercel AI Gateway matrix (recommended for cost/correctness comparisons)

```bash
export AI_GATEWAY_API_KEY=...
# Optional: CASE_LIMIT=3 SPEND_CAP_USD=2.00 GATEWAY_MODEL_NEW=openai/gpt-6-luna
./scripts/bench_llm_gateway.sh
```

Runs old default (`openai/gpt-4o`) vs new cheap default (`openai/gpt-6-luna`) with cascade on/off, writes `benches/results/RESULTS-llm-gateway-<timestamp>.md`.

## Makefile helpers

```bash
make bench          # criterion only
make bench-http     # HTTP only (expects server on :4444)
make bench-all      # scripts/run_benchmarks.sh
```

Notes on the script:

- It creates the table through the API, ingests `tutorials/data/insurance/*.txt` with `generate_summaries=true` and `markdown_aware` chunking, then runs the 12 REASON cases (`--skip-xref`; set `SKIP_XREF=0` to add the cross-reference suite). It starts a fresh server and DB for each cell.
- Token counts come from the server's `/metrics` counters, priced at live Gateway list prices (no cache discount). `SPEND_CAP_USD` is cumulative across cells.
- `CELLS="new:true old:true"` runs a subset, and `PRIOR_CELLS` merges cell files from an earlier run into the summary.
- The cascade cells need `WITH_RERANKER=1` (builds `--features reranker`, which needs OpenSSL headers or `OPENSSL_DIR`). Default local model is **bge-reranker-v2-m3 INT8** (~571 MB download; set `REASONDB_RERANK_MODEL=bge-reranker-base` for the smaller ~279 MB base). Budget under ~2 GB RSS for the shared process-wide model.
- "Accuracy" is the harness's term-match pass rate, not a human-judged correctness score.

#### Results: 2026-12-14 run (12 REASON cases, bge-reranker-base, threshold 0.55)

See `benches/results/RESULTS-llm-gateway-20261213T222359Z.md` for the full tables (query, trace and ingest phases).

| Model | Cascade | Pass (term match) | LLM calls | Input tok | Output tok | Query cost | p50 | p95 | Escalation |
|---|---|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 11/12 | 44 | 120,938 | 1,263 | $0.3150 | 0.94 s | 1.34 s | n/a |
| openai/gpt-6-luna | off | 11/12 | 44 | 121,514 | 16,975 | $0.0206 | 4.50 s | 5.96 s | n/a |
| openai/gpt-6-luna | on | 11/12 | 31 | 74,755 | 11,420 | $0.0132 | 9.59 s | 12.56 s | 58.8% |
| openai/gpt-4o | on | 11/12 | 32 | 84,649 | 889 | $0.2205 | 6.33 s | 9.31 s | 70.2% |

Ingest cost (summaries for 1,927 nodes) was $2.98 with gpt-4o and $0.24 with gpt-6-luna. The cascade cut query LLM calls by about 30% on both models, but added latency on this shared CPU-only machine. The cascade cells ran after fixing the reranker so it loads once per process rather than once per query.

#### Results: 2026-12-14 run (12 REASON cases, bge-reranker-v2-m3 INT8, threshold 0.55 — miscalibrated)

Cascade-on cells re-run with the new default reranker (`BAAI/bge-reranker-v2-m3` INT8, commit 74ab96a) **before** the per-model threshold fix. Full tables: `benches/results/RESULTS-llm-gateway-20261213T225506Z.md` (the cascade-off rows in that file are the earlier cells, merged via `PRIOR_CELLS`).

| Model | Reranker | Pass (term match) | LLM calls | Input tok | Output tok | Query cost | p50 | p95 | Escalation |
|---|---|---|---|---|---|---|---|---|---|
| openai/gpt-6-luna | bge-reranker-base | 11/12 | 31 | 74,755 | 11,420 | $0.0132 | 9.59 s | 12.56 s | 58.8% |
| openai/gpt-6-luna | bge-reranker-v2-m3 | 11/12 | 4 | 2,546 | 530 | $0.0005 | 6.77 s | 11.22 s | 0.7% |
| openai/gpt-4o | bge-reranker-base | 11/12 | 32 | 84,649 | 889 | $0.2205 | 6.33 s | 9.31 s | 70.2% |
| openai/gpt-4o | bge-reranker-v2-m3 | 10/12 | 5 | 5,365 | 93 | $0.0143 | 6.11 s | 8.09 s | 3.3% |

- Case #5 (multi-condition, hazardous activity claim) still fails on both models (0% term recall). With gpt-4o, case #9 also dropped below the 50% term-match bar (33%).
- With v2-m3 and threshold **0.55**, almost every candidate cleared the bar (v2-m3 emits raw logits roughly in [-1, 8.2], so 0.55 is far too low). Those cascade-on cost numbers are **not** representative of a calibrated cascade.
- Ingest was re-run for each cell in that run: $0.24 with gpt-6-luna and $2.93 with gpt-4o. Cumulative with prior cascade-off cells: about $6.73.
- Latency is on a shared CPU-only machine, and both models' pass counts are single runs, so differences of one case are within noise.

#### Per-model cascade threshold (commit `1bbe34d`)

`REASONDB_RERANK_THRESHOLD` now defaults per model (override with the env var):

| Model | Default threshold | Scale |
|---|---|---|
| `bge-reranker-v2-m3` | **6.5** | Raw logits; calibrated on the 12 insurance REASON cases to escalate ~40% of candidates |
| `bge-reranker-base` | **0.55** | Unchanged from the original cascade default |

Re-calibrate on your corpus with `RUST_LOG=reasondb_core::engine=debug` (logs every cascade score) and the helpers under `scripts/rerank_calibration/`. Re-run the gateway cascade-on cells after this change before treating query cost as the production estimate.



#### Results: 2026-12-14 calibrated threshold (bge-reranker-v2-m3 INT8, threshold 6.5)

**Calibration.** Both rerankers emit raw logits, so the original `0.55` threshold sits far below v2-m3's range (batch top scores run from about -1.1 to 8.2, median about 6.5) and almost nothing escalated. To calibrate without spending much on the LLM, I ran the 12 insurance REASON queries once on the gpt-4o-ingested DB with `REASONDB_RERANK_THRESHOLD=1000` (always escalate, gpt-6-luna as verifier, about $0.02) and `RUST_LOG=reasondb_core::engine=debug`. This logged all 548 candidate scores in 30 BM25 batches and gave an LLM verdict for each candidate. Scripts: `scripts/rerank_calibration/`; full output: `benches/results/RERANK-calibration-v2m3.md`.

- The reranker only weakly separates candidates the LLM kept from those it rejected: candidate-level AUC is **0.65** (28 kept versus 520 rejected; median score 0.60 versus -0.43, with heavy overlap). Batch top score separates batches that contain a kept node from those that don't a little better (AUC 0.73; mean top score 6.4 versus 4.0).
- The cascade has one knob (batch top score), so the choice was a threshold where roughly 30–50% of candidates escalate: 5.0 gives 22%, 5.5–6.0 gives 27%, **6.5 gives 40%** (15 of 30 batches), 7.0 gives 63%, and 8.0 gives 91%. 6.5 sits in the natural gap between batch tops of 6.35 and 6.62, and just above the cluster of weak batches (top score of 6.35 or lower).
- Default is now per model: **6.5** for `bge-reranker-v2-m3`, **0.55** for `bge-reranker-base` (unchanged). `REASONDB_RERANK_THRESHOLD` still overrides both.
- Caveat: calibrated on 12 queries and one corpus; treat 6.5 as a starting point.

**Results** (same 12 cases, cascade on; cost is query phase only, at gateway list prices):

| Model | Reranker / threshold | Pass | LLM calls | Query cost | p50 | p95 | Escalation |
|---|---|---|---|---|---|---|---|
| gpt-6-luna | bge-reranker-base / 0.55 | 11/12 | 31 | $0.0132 | 9.59 s | 12.56 s | 58.8% |
| gpt-6-luna | v2-m3 / 0.55 | 11/12 | 4 | $0.0005 | 6.77 s | 11.22 s | 0.7% |
| gpt-6-luna | v2-m3 / 6.5, run A | 10/12 | 31 | $0.0129 | 10.18 s | 13.23 s | 59.6% |
| gpt-6-luna | v2-m3 / 6.5, run B (re-ingested) | 11/12 | 34 | $0.0157 | 10.24 s | 13.30 s | 73.1% |
| gpt-4o | bge-reranker-base / 0.55 | 11/12 | 32 | $0.2205 | 6.33 s | 9.31 s | 70.2% |
| gpt-4o | v2-m3 / 0.55 | 10/12 | 5 | $0.0143 | 6.11 s | 8.09 s | 3.3% |
| gpt-4o | v2-m3 / 6.5 | 11/12 | 49 | $0.3789 | 9.82 s | 16.27 s | 50.6% |

Full tables: `benches/results/RESULTS-llm-gateway-20261213T232930Z.md` (luna run A and gpt-4o) and `benches/results/RESULTS-llm-gateway-20261213T233921Z.md` (luna run B, with gpt-4o merged in). Luna run A's ingest was not metered because of a script bug fixed in the same change (it restarted the server after ingest, which reset the counters). Its ingest cost about $0.24, like the other luna ingests.

- **Case #5** (hazardous occupation or extreme sport) still fails: 0% term recall on luna in both runs, and 33% on gpt-4o (up from 0%, but below the 50% bar). **Case #9** (pre-existing mental health) now passes on every calibrated run (luna 100% in both, gpt-4o 67%). It was 33% on gpt-4o at 0.55. Luna run A also failed case #11 (1 result, 33%), which passed in run B, so one-case swings are run-to-run noise.
- **The calibrated cascade does not pay off in this setup.** Escalation went back up to the base reranker's level (50–73%), so the savings from skipping the LLM are gone: gpt-4o made 49 calls and cost $0.379, more than the cascade-off run (44 calls, $0.315), and every cascade-on cell is slower than cascade-off on this CPU-only machine (p50 about 10 s versus 0.94 s for gpt-4o and 4.50 s for luna). Luna escalated more often than gpt-4o (60–73% versus 51%) because its DB was ingested with luna's summaries, which the reranker scores lower than gpt-4o's. A threshold calibrated on one ingest therefore does not transfer exactly to another.
- The cascade skips the LLM only when a batch's top score is high, and then accepts every node scoring at least `min_confidence` (0.3). With raw logits that accepts many nodes the LLM would have rejected (212 false positives versus 14 true positives at the old 0.55 setting). A better design would be a second accept threshold, or a score calibrated to a probability. That change is not made here.
