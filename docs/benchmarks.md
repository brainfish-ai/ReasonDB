# ReasonDB Benchmark Suite

Reproducible local benchmarks for core storage, search, ingest, tree traversal, and the live HTTP API. **No paid LLM API keys are required** for the default suite. Traversal benches use `MockReasoner`; HTTP ingest uses `generate_summaries: false` and `chunk_strategy: markdown_aware`.

Optional live LLM quality/cost runs use the Vercel AI Gateway matrix (`scripts/bench_llm_gateway.sh`) and write under `benches/results/RESULTS-llm-gateway-*.md`. Costs below are Gateway **list prices** (no cache discount). Pass rate is the harness term-match bar, not a human judgment.

## Latest conclusions (2026-12-14)

Insurance corpus: 4 policy documents → **1,927** summarized nodes; **12** REASON cases.

| Finding | Detail |
|---|---|
| **Default model** | `openai/gpt-6-luna` matches `openai/gpt-4o` at **11/12** with cascade off |
| **Query cost** | luna **$0.0206** vs gpt-4o **$0.3150** (~15× cheaper); p50 **4.50 s** vs **0.94 s** |
| **Ingest cost** | luna **~$0.24** vs gpt-4o **~$2.98** for 1,927 nodes (~12× cheaper) |
| **Cascade** | Optional, **off by default**. Calibrated `bge-reranker-v2-m3` @ threshold **6.5** does **not** beat cascade-off on CPU (escalation ~50–73%, p50 ~10 s; gpt-4o cascade-on costs more than off) |
| **Local reranker footprint** | v2-m3 INT8 ~571 MB download; ~1.46 GB RSS after score; p50 **637.9 ms** for 60 candidates |

Primary sources: `benches/results/RESULTS-llm-gateway-20261213T233921Z.md`, `…T232930Z.md`, `…T222359Z.md`, `RERANK-calibration-v2m3.md`, `RESULTS-rerank-cpu-probe.md`.

### Calibrated cascade (v2-m3 @ 6.5)

Reranker scores are **raw logits**. Threshold **0.55** (kept for `bge-reranker-base`) is far too low for v2-m3 (batch tops roughly −1.1…8.2). Calibration on 12 always-escalate queries (`REASONDB_RERANK_THRESHOLD=1000`, gpt-6-luna verifier) logged 548 candidates / 30 batches: candidate AUC **0.65**; **6.5** escalates ~40% of candidates. Full dump: `benches/results/RERANK-calibration-v2m3.md`. Helpers: `scripts/rerank_calibration/`.

| Model | Setup | Pass | LLM calls | Query cost | p50 | Escalation |
|---|---|---|---|---|---|---|
| gpt-6-luna | cascade off | 11/12 | 44 | $0.0206 | 4.50 s | n/a |
| gpt-4o | cascade off | 11/12 | 44 | $0.3150 | 0.94 s | n/a |
| gpt-6-luna | v2-m3 @ 6.5, run B | 11/12 | 34 | $0.0157 | 10.24 s | 73.1% |
| gpt-4o | v2-m3 @ 6.5 | 11/12 | 49 | $0.3789 | 9.82 s | 50.6% |
| gpt-6-luna | v2-m3 @ 6.5, run A | 10/12 | 31 | $0.0129 | 10.18 s | 59.6% |

Per-model defaults: **6.5** for `bge-reranker-v2-m3`, **0.55** for `bge-reranker-base` (`REASONDB_RERANK_THRESHOLD` overrides). Caveat: calibrated on one corpus; treat 6.5 as a starting point. Re-calibrate with `RUST_LOG=reasondb_core::engine=debug`.

Why cascade does not win here: escalation returns to base-reranker levels, every cascade-on cell is slower on CPU-only hardware, and accepting nodes by raw logit ≥ `min_confidence` (0.3) over-accepts vs the LLM. A second accept threshold (or probability calibration) is future work.

## Recall eval: expansion, aliases, sufficiency (PR #58, 2026-12-14)

68-case eval (`tutorials/data/insurance/eval/insurance_reason_eval.json`: 12 legacy, 14 paraphrase, 9 abstain, 33 other), `openai/gpt-6-luna` through the Vercel AI Gateway, cascade off, `nocache=true`, `JUDGE=1` (luna as judge), one run per cell. Costs are gateway list prices (luna: $0.10/M input, $0.50/M output). Flags: `REASONDB_QUERY_EXPAND`, `REASONDB_INGEST_ALIASES`, `REASONDB_SUFFICIENCY_CHECK`, `REASONDB_SUFFICIENCY_RETRY`.

| Cell | Pass | Term recall | Gold@5 (non-abstain) | Judge (non-abstain) | Paraphrase | Abstain | Case #5 | LLM calls | Query cost | p50 / p95 | Retried | Returned nothing / abstained | Queries expanded |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Baseline (all four flags off, no-alias ingest) | 57/68 | 79% | 63% | 38% | 8/14 | 8/9 | fail | 434 | $0.206 | 5.2 / 8.3 s | 0 | 13/68 | 0 |
| All four flags on (alias ingest; pre-default-change) | 61/68 | 84% | 61% | 65% | 11/14 | 7/9 | fail | 311 | $0.119 | 4.0 / 9.3 s | 11 | 11/68 | 14 |
| Expansion only (alias ingest) | **63/68** | **88%** | **68%** | 41% | **13/14** | 7/9 | fail | 513 | $0.223 | 6.9 / 9.8 s | 0 | 7/68 | 49 |
| Sufficiency + retry only (alias ingest) | 54/68 | 78% | 55% | 37% | 8/14 | **9/9** | fail | 398 | $0.191 | 5.2 / 8.4 s | 0 | 20/68 | 0 |

Ingest (1,927 nodes, luna): no aliases **$0.240**, with aliases **$0.262** (+9%). The three alias-ingest cells share one ingest. Combined machine-readable results: `benches/results/pr58-recall-eval-2026-12-14.json` (per-cell files: `insurance-20261214T0548*` baseline, `T0555*` new, `T0615*` expansion only, `T0608*` sufficiency only).

What the numbers say (single run per cell, so differences of 1-2 cases are within noise):

- **Query expansion is the quality win.** Paraphrase 8/14 to 13/14 and +6 passes overall, for ~18% more LLM calls and ~1.7 s more p50.
- **Sufficiency check alone hurts.** It lifts abstain accuracy to 9/9 but over-abstains: 20 queries abstained, and 6 normal cases that passed at baseline now fail (e.g. `ip-03`, `prem-02`, `icp-04`). With expansion off the retry cannot fire (0 retries). **Follow-up:** `REASONDB_SUFFICIENCY_CHECK` / `REASONDB_SUFFICIENCY_RETRY` default to **off** (opt-in) pending threshold recalibration; expansion and ingest aliases stay on by default.
- **All on** is cheaper and faster than baseline (311 vs 434 calls, p50 4.0 vs 5.2 s) but gives back 2 passes versus expansion only. Over-abstention on `icp-01` (strong BM25 evidence, verifier confidence 0.70) and `para-01`, and a false answer on `abstain-08` (verifier confidence 1.00 on unrelated text) explain most of the gap.
- **Case #5 still fails in every cell.** Term recall is 33% (needs 50%). The eval term `dangerous` never occurs in the corpus (it says "occupation, sport or pastime"), so the best possible is 2/3 terms.
- The judge score is unstable between cells (65% all-on vs 41% expansion-only on similar evidence); treat it as indicative only. The judge sees only the first 2,500 characters of concatenated result text.
- Judge calls are not in the gateway counters (est. under $0.17 for all cells).

Harness fixes made for this run: REASON queries containing an apostrophe were sent unescaped and failed to parse (4 paraphrase cases returned HTTP 400); the judge used `max_tokens: 8`, which luna's reasoning consumed, so every non-abstain case scored empty; per-case trace flags and retry/expansion/abstain counts are now recorded in the JSON report.

Eval label notes: `abstain-08` (workers compensation / WorkCover NSW) is not strictly out of corpus (the PDS and Income Care Plus documents mention workers compensation), and several abstain cases (`abstain-04` Medicare, `abstain-07` travel) share terms with the corpus. Their gold is "no relevant answer", which is defensible but ambiguous.

## Gap-driven alias mining (opt-in)

`REASONDB_GAP_ALIASES=1` runs after BM25 indexing: for each leaf, generate `REASONDB_GAP_QUESTIONS_PER_NODE` (default 3) lay questions from section title+text only, probe BM25+rerank top-`REASONDB_GAP_TOP_K` (default 5), and index bridging aliases only on misses. Works with or without `REASONDB_INGEST_ALIASES`. Prometheus counters: `reasondb_gap_questions_total`, `reasondb_gap_found_total`, `reasondb_gap_aliases_added_total` (reported in bench cell JSON as `gap_*`).

```bash
# Gap-mining cell (luna, cascade off). Needs AI_GATEWAY_API_KEY — do not run in VMs without it.
export AI_GATEWAY_API_KEY=...
CELLS="new:false:gap" JUDGE=1 \
  ./scripts/bench_llm_gateway.sh

# Gap mining without blanket ingest aliases:
REASONDB_INGEST_ALIASES=0 CELLS="new:false:gap" JUDGE=1 \
  ./scripts/bench_llm_gateway.sh
```

### Gap-mining benchmark (2026-12-14, gpt-6-luna, 68-case eval, single run per cell)

Cascade off, sufficiency check off, query expansion on, judge on. Raw output: `benches/results/pr59-gap-aliases/{A,B,C}/`.

| Cell | Pass | Term recall | Gold@5 | Judge | Paraphrase | Abstain | Domain | Case #5 | LLM calls | Query cost | p50 / p95 | Ingest cost |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| A. control (blanket aliases) | 63/68 | 86.9% | 73.0% | 47% | 13/14 | 7/9 | 32/33 | fail | 501 | $0.221 | 7.5 s / 11.0 s | $0.262 (cached, PR #58 ingest) |
| B. gap + blanket | 61/68 | 84.8% | 65.7% | 63% | 13/14 | 5/9 | 32/33 | fail | 274 | $0.108 | 3.7 s / 5.7 s | $0.751 |
| C. gap only | 59/68 | 81.1% | 63.5% | 63% | 12/14 | 5/9 | 31/33 | fail | 272 | $0.107 | 3.9 s / 6.3 s | $0.736 |

Gap mining (B / C): 5,775 / 5,769 synthetic questions, 4,273 / 4,320 counted as retrieval gaps (about 74%), 12,113 / 12,302 aliases added (about 6.3 per section on top of the existing ones). Ingest took about 15 min (B) with concurrent LLM batches.

Takeaways: gap mining did **not** improve pass rate, term recall, Gold@5 or paraphrase accuracy over the blanket-alias control. It lowered abstention accuracy (7/9 to 5/9, because off-topic questions now find lexical matches) and cut query-time LLM calls by about 45% because BM25 evidence looks "strong" and weak-evidence expansion fires far less (49 to 7 of 68 queries). The LLM judge score rose (non-abstain cases about 43% to 64%) even though Gold@5 fell. Each cell is one run, so differences of 1-2 cases are noise. Gap mining roughly triples ingest cost versus blanket aliases alone and is not recommended on by default.

Fixes made while benchmarking: gap-mining LLM batches now run up to 8 concurrently (they were strictly sequential, so a 4-document ingest ran past 30 minutes), and the BM25 probe strips punctuation (apostrophes such as "I'm" failed to parse and were miscounted as gaps).

## Quick start (non-LLM)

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

```bash
make bench          # criterion only
make bench-http     # HTTP only (expects server on :4444)
make bench-all      # scripts/run_benchmarks.sh
```

### What is measured

| Workload | Harness | Notes |
|---|---|---|
| `redb` node get / batched `get_nodes_by_ids` / `get_children` / batched insert | Criterion (`reasondb-core`) | Synthetic 2k-leaf tree |
| Tantivy index bulk + search latency (p50/p95/p99 via Criterion samples) | Criterion (`reasondb-core`) | Deterministic local corpus |
| Tree / beam traversal throughput | Criterion (`reasondb-core`) | `MockReasoner` (no network LLM) |
| Markdown-aware chunking + ingest-and-store | Criterion (`reasondb-ingest`) | `IngestPipeline::without_llm()` |
| Live HTTP endpoint latency / QPS | `reasondb-bench-http` (Rust) | Health, tables, docs, tree, RQL `SEARCH`, relations, backup, export |

### Individual commands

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

Criterion also writes HTML reports under `target/criterion/*/report/index.html`. Prefer the **middle** estimate across same-machine before/after runs; absolute numbers vary with CPU and disk.

### HTTP harness notes

`reasondb-bench-http` prints `p50_ms`, `p95_ms`, `p99_ms`, `mean_ms`, and `qps`. `ok/fail` must be all ok for a clean run. Export paths are sandboxed to the server data directory. Backup verification requires the checksum fix for multi-document snapshots.

## Live LLM quality / cost

```bash
RUSTC_WRAPPER="" cargo run --release -p reasondb-bench --bin reasondb-bench-insurance -- \
  --base-url http://127.0.0.1:4444 \
  --table aia_insurance \
  --table-id tbl_93301215 \
  --case-limit 12 \
  --json-out benches/results/insurance.json
```

Requires a configured LLM provider (`AI_GATEWAY_API_KEY` / `REASONDB_LLM_API_KEY`).

### Vercel AI Gateway matrix

```bash
export AI_GATEWAY_API_KEY=...
# Optional: CASE_LIMIT=3 SPEND_CAP_USD=2.00 GATEWAY_MODEL_NEW=openai/gpt-6-luna
./scripts/bench_llm_gateway.sh
```

Compares `openai/gpt-4o` vs `openai/gpt-6-luna` with cascade on/off; writes `benches/results/RESULTS-llm-gateway-<timestamp>.md`.

Script notes:

- Creates the table via API, ingests `tutorials/data/insurance/*.txt` with `generate_summaries=true` and `markdown_aware`, then runs 12 REASON cases (`--skip-xref`; `SKIP_XREF=0` adds the cross-reference suite). Fresh server/DB per cell unless ingest cache is reused.
- Token counts from `/metrics`, priced at Gateway list prices. `SPEND_CAP_USD` is cumulative. When caching an ingest DB, metrics are snapshotted **before** the server restart that resets counters.
- `CELLS="new:true old:true"` runs a subset; `PRIOR_CELLS` merges earlier cell files into the summary.
- Cascade cells need `WITH_RERANKER=1` (`--features reranker`; OpenSSL headers or `OPENSSL_DIR`). Default local model: **bge-reranker-v2-m3 INT8** (~571 MB; or `REASONDB_RERANK_MODEL=bge-reranker-base` ~279 MB). Budget under ~2 GB RSS for the shared process-wide model.

## Historical runs (2026-12-14)

Organised oldest → newest. Prefer the [Latest conclusions](#latest-conclusions-2026-12-14) table for production estimates.

### 1. Cascade-off + `bge-reranker-base` @ 0.55

File: `benches/results/RESULTS-llm-gateway-20261213T222359Z.md`.

| Model | Cascade | Pass | LLM calls | Query cost | p50 | Escalation |
|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 11/12 | 44 | $0.3150 | 0.94 s | n/a |
| openai/gpt-6-luna | off | 11/12 | 44 | $0.0206 | 4.50 s | n/a |
| openai/gpt-6-luna | on (base @ 0.55) | 11/12 | 31 | $0.0132 | 9.59 s | 58.8% |
| openai/gpt-4o | on (base @ 0.55) | 11/12 | 32 | $0.2205 | 6.33 s | 70.2% |

Ingest: ~$2.98 (gpt-4o) / ~$0.24 (luna) for 1,927 nodes. Cascade cut query LLM calls ~30% vs off for the **base** reranker, at higher CPU latency. Cascade cells used a process-wide shared reranker (not per-query reload).

### 2. v2-m3 INT8 @ threshold 0.55 (miscalibrated)

File: `benches/results/RESULTS-llm-gateway-20261213T225506Z.md` (cascade-on only; cascade-off rows merged from prior via `PRIOR_CELLS`).

With v2-m3 logits and threshold **0.55**, almost every candidate cleared the bar → artificial near-zero escalation (luna 0.7%, gpt-4o 3.3%). **Do not use these cascade-on costs** as a production estimate. Cascade-off rows in that file remain valid.

### 3. Calibrated v2-m3 @ 6.5

Files: `RESULTS-llm-gateway-20261213T232930Z.md` (luna run A + gpt-4o), `RESULTS-llm-gateway-20261213T233921Z.md` (luna run B + gpt-4o). See the summary table under [Latest conclusions](#latest-conclusions-2026-12-14).

- **Case #5** (hazardous occupation / extreme sport) still fails the term-match bar on calibrated runs.
- **Case #9** (pre-existing mental health) passes on calibrated runs (was weak on gpt-4o at 0.55).
- One-case swings (e.g. luna run A vs B on case #11) are run-to-run noise.
- Luna often escalates more than gpt-4o because its ingest summaries score lower under the same threshold.

### Expanded eval (68 cases) and cache bypass

The default insurance harness loads `tutorials/data/insurance/eval/insurance_reason_eval.json` (≥60 cases). The historical 12 queries remain as the `legacy: true` prefix (`LEGACY_ONLY=1` / `--legacy-only`). The matrix helper reports term recall, gold recall@k, optional judge score, abstention accuracy, LLM calls, cost, and latency.

**Query-cache note:** `POST /v1/query` accepts `"nocache": true`. The insurance bench always sets it. Matrix cells also start a fresh server process (empty in-memory cache). Within a cell the 12/68 queries are unique, so the historical gpt-4o **p50 0.94 s** figure is not explained by query-cache hits; treat it as genuine model/path latency for that suite.
