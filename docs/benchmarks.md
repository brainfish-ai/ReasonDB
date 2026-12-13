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
