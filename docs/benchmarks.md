# ReasonDB Benchmark Suite

Reproducible local benchmarks for core storage, search, ingest, tree traversal, and the live HTTP API. **No paid LLM API keys are required** for the default suite. Traversal benches use `MockReasoner`; HTTP ingest uses `generate_summaries: false` and `chunk_strategy: markdown_aware`.

Optional live LLM quality/cost runs use the Vercel AI Gateway matrix (`scripts/bench_llm_gateway.sh`) and write under `benches/results/RESULTS-llm-gateway-*.md`. Costs below are Gateway **list prices** (no cache discount). Pass rate is the harness term-match bar (≥50% expected terms), not a human judgment.

## Latest conclusions (2026-12-14)

Insurance corpus: 4 policy documents → **1,927** summarized nodes. Default eval: **68** REASON cases (`tutorials/data/insurance/eval/insurance_reason_eval.json`: 12 legacy, 14 paraphrase, 9 abstain, 33 domain). Default LLM: **`openai/gpt-6-luna`** via Vercel AI Gateway. Cascade **off**. Local reranker default when enabled: **bge-reranker-v2-m3 INT8**.

**Current main defaults** (after [PR #58](https://github.com/brainfish-ai/ReasonDB/pull/58)): `REASONDB_QUERY_EXPAND=1`, `REASONDB_INGEST_ALIASES=1`, `REASONDB_SUFFICIENCY_CHECK` / `REASONDB_SUFFICIENCY_RETRY` **off** (opt-in). `REASONDB_DECISION_PROVIDER` defaults to **`decisions`** (`typesafe-ai/jev-1.14.0`); a decisions headline cell is **pending re-bench**.

| Config | Pass | Term recall | Gold@5 | Judge | Paraphrase | Abstain | Domain | Legacy | LLM calls | Query cost | p50 / p95 | Ingest |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Baseline (all PR #58 features off, no-alias ingest) | 57/68 | 79% | 63% | 38% | 8/14 | 8/9 | — | 11/12 | 434 | $0.206 | 5.2 / 8.3 s | $0.240 |
| **Current defaults** (expand + aliases; sufficiency off) | **63/68** | **86.9%** | **73.0%** | **47%** | **13/14** | 7/9 | **32/33** | 11/12 | 501 | $0.221 | 7.5 / 11.0 s | $0.262 |

Sources: `benches/results/pr58-recall-eval-2026-12-14.json` (baseline), `benches/results/current-defaults-2026-12-14/` (defaults; measured on commit `1482e20` cell A, branch `cursor/gap-driven-alias-mining-0428`, with the PR #58 alias ingest cache reused — ingest cost $0.262 is from that shared ingest).

### Caveats

- **Single run per cell.** Differences of 1–2 cases are noise; treat the LLM judge as indicative only (± about 6 points between similar cells).
- **Legacy case #5** fails in every config. Term recall is 33% (needs 50%). The expected term `dangerous` never occurs in the corpus (it says “occupation, sport or pastime”), so the best possible is 2/3 terms.
- Judge calls are not in the gateway query counters.
- Cascade stays **off by default**. Calibrated v2-m3 @ threshold **6.5** does not beat cascade-off on CPU-only hosts (see [Historical runs](#historical-runs-2026-12-14)).

### Reproduce

```bash
export AI_GATEWAY_API_KEY=...
JUDGE=1 ./scripts/bench_llm_gateway.sh

# Reuse a previously ingested DB
SKIP_INGEST=1 INGEST_CACHE_DIR=/path/to/cache JUDGE=1 ./scripts/bench_llm_gateway.sh
```

Config knobs: [`docs/guides/configuration.mdx`](./guides/configuration.mdx) (`REASONDB_QUERY_EXPAND`, `REASONDB_INGEST_ALIASES`, `REASONDB_SUFFICIENCY_*`, …).

## Recall eval ablations (PR #58)

Same 68-case eval, `openai/gpt-6-luna`, cascade off, `nocache=true`, `JUDGE=1`, one run per cell. Flags: `REASONDB_QUERY_EXPAND`, `REASONDB_INGEST_ALIASES`, `REASONDB_SUFFICIENCY_CHECK`, `REASONDB_SUFFICIENCY_RETRY`.

| Cell | Pass | Term recall | Gold@5 (non-abstain) | Judge (non-abstain) | Paraphrase | Abstain | Case #5 | LLM calls | Query cost | p50 / p95 | Retried | Returned nothing / abstained | Queries expanded |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| Baseline (all four flags off, no-alias ingest) | 57/68 | 79% | 63% | 38% | 8/14 | 8/9 | fail | 434 | $0.206 | 5.2 / 8.3 s | 0 | 13/68 | 0 |
| All four flags on (alias ingest; pre-default-change) | 61/68 | 84% | 61% | 65% | 11/14 | 7/9 | fail | 311 | $0.119 | 4.0 / 9.3 s | 11 | 11/68 | 14 |
| Expansion only (alias ingest) | **63/68** | **88%** | **68%** | 41% | **13/14** | 7/9 | fail | 513 | $0.223 | 6.9 / 9.8 s | 0 | 7/68 | 49 |
| Sufficiency + retry only (alias ingest) | 54/68 | 78% | 55% | 37% | 8/14 | **9/9** | fail | 398 | $0.191 | 5.2 / 8.4 s | 0 | 20/68 | 0 |

Ingest (1,927 nodes, luna): no aliases **$0.240**, with aliases **$0.262** (+9%). The three alias-ingest cells share one ingest. Combined machine-readable results: `benches/results/pr58-recall-eval-2026-12-14.json` (per-cell files: `insurance-20261214T0548*` baseline, `T0555*` all-on, `T0615*` expansion only, `T0608*` sufficiency only).

What the numbers say:

- **Query expansion is the quality win.** Paraphrase 8/14 → 13/14 and +6 passes overall versus baseline, for more LLM calls and higher p50. That is why expansion stays **on** by default; the [current-defaults](#latest-conclusions-2026-12-14) cell above is the same feature set (expand + aliases, sufficiency off) on a later run.
- **Sufficiency check alone hurts.** It lifts abstain accuracy to 9/9 but over-abstains (20 queries abstained). Defaults stay **off** pending threshold recalibration.
- **All on** is cheaper/faster than baseline but gives back 2 passes versus expansion only.

Eval label notes: `abstain-08` (workers compensation / WorkCover NSW) is not strictly out of corpus, and several abstain cases share terms with the corpus. Their gold is “no relevant answer”, which is defensible but ambiguous.

## Gap-driven alias mining (opt-in)

`REASONDB_GAP_ALIASES` stays **off** by default. The first Dec-14 A/B/C run (below) used a noisy miner (~74% of probes counted as gaps, ~6.3 aliases/leaf) and is **not** a clean accuracy baseline — see caveats. Tightened defaults (BM25-pool miss, per-node cap, novelty/DF filters, skip short leaves) aim to cut alias noise while keeping query cost/latency wins; re-benchmark before treating numbers as guidance.

`REASONDB_GAP_ALIASES=1` runs after BM25 indexing: for each eligible leaf, generate `REASONDB_GAP_QUESTIONS_PER_NODE` (default 2) lay questions from section title+text only, probe BM25 top-`REASONDB_GAP_BM25_POOL` (default 20), and index at most `REASONDB_GAP_MAX_ALIASES_PER_NODE` (default 3) novelty- and DF-filtered bridging aliases only on lexical misses (one alias-generation trigger per node). Works with or without `REASONDB_INGEST_ALIASES`. Prometheus counters: `reasondb_gap_questions_total`, `reasondb_gap_found_total`, `reasondb_gap_aliases_added_total` (reported in bench cell JSON as `gap_*`).

```bash
# Fresh three-cell re-bench (control / gap+blanket / gap-only). Needs AI_GATEWAY_API_KEY.
# Do NOT use SKIP_INGEST=1 unless the ingest cache also contains reasondb_search_index/.
export AI_GATEWAY_API_KEY=...
JUDGE=1 CELLS="new:false,new:false:gap" ./scripts/bench_llm_gateway.sh
REASONDB_INGEST_ALIASES=0 JUDGE=1 CELLS="new:false:gap" ./scripts/bench_llm_gateway.sh

# Optional knobs (defaults shown):
# REASONDB_GAP_QUESTIONS_PER_NODE=2 REASONDB_GAP_BM25_POOL=20 \
# REASONDB_GAP_MAX_ALIASES_PER_NODE=3 REASONDB_GAP_MIN_SECTION_CHARS=120 \
# REASONDB_GAP_MAX_DF_FRACTION=0.12
```

### Gap-mining benchmark (2026-12-14, gpt-6-luna, 68-case eval, single run per cell)

Cascade off, sufficiency check off, query expansion on, judge on. Raw output: `benches/results/pr59-gap-aliases/{A,B,C}/` (kept for history; safe to trim bulky raw dumps before merge if desired).

| Cell | Pass | Term recall | Gold@5 | Judge | Paraphrase | Abstain | Domain | Case #5 | LLM calls | Query cost | p50 / p95 | Ingest cost |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| A. control (blanket aliases) | 63/68 | 86.9% | 73.0% | 47% | 13/14 | 7/9 | 32/33 | fail | 501 | $0.221 | 7.5 s / 11.0 s | $0.262 (cached, PR #58 ingest) |
| B. gap + blanket | 61/68 | 84.8% | 65.7% | 63% | 13/14 | 5/9 | 32/33 | fail | 274 | $0.108 | 3.7 s / 5.7 s | $0.751 |
| C. gap only | 59/68 | 81.1% | 63.5% | 63% | 12/14 | 5/9 | 31/33 | fail | 272 | $0.107 | 3.9 s / 6.3 s | $0.736 |

Gap mining (B / C): 5,775 / 5,769 synthetic questions, 4,273 / 4,320 counted as retrieval gaps (about 74%), 12,113 / 12,302 aliases added (about 6.3 per section on top of the existing ones). Ingest took about 15 min (B) with concurrent LLM batches.

**Caveats (why this run is not a fair control comparison):**
- **Cell A reused ingest without the Tantivy sidecar.** `SKIP_INGEST` copied `reasondb.redb` but not `reasondb_search_index/`, so every query had `top_bm25=0.00` and weak-evidence expansion fired on 49/68 queries. Pass/Gold@5/abstain for A are therefore not comparable to B/C (which had a real BM25 index, median top score ~57). The bench script now caches and restores the search index.
- **Gap miss bar was too loose for “vocabulary gap”.** Probes used BM25+rerank top-5; lay questions often failed ranking among sibling sections even when BM25 could still find the source, so ~74% of probes became gaps.
- **Alias bloat hurt abstain and Gold@5.** Generic aliases matched out-of-corpus queries (abstain 7/9 → 5/9) and inflated BM25 so expansion barely fired (7/68), dropping Gold@5 (73% → 66%).

Post-run fixes on this branch: concurrent gap LLM batches (8), punctuation-safe BM25 probes, BM25-pool miss + per-node alias cap + novelty/DF filters + skip short leaves, and ingest-cache search-index restore. Re-run the commands above before updating the table.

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
  --json-out benches/results/insurance.json
```

Requires a configured LLM provider (`AI_GATEWAY_API_KEY` / `REASONDB_LLM_API_KEY`). The harness defaults to the 68-case eval; use `--legacy-only` / `LEGACY_ONLY=1` for the historical 12-case subset.

### Vercel AI Gateway matrix

```bash
export AI_GATEWAY_API_KEY=...
# Optional: CASE_LIMIT=3 SPEND_CAP_USD=2.00 GATEWAY_MODEL_NEW=openai/gpt-6-luna JUDGE=1
./scripts/bench_llm_gateway.sh
```

Writes `benches/results/RESULTS-llm-gateway-<timestamp>.md`.

Script notes:

- Creates the table via API, ingests `tutorials/data/insurance/*.txt` with `generate_summaries=true` and `markdown_aware`, then runs the eval (`--skip-xref`; `SKIP_XREF=0` adds the cross-reference suite). Fresh server/DB per cell unless ingest cache is reused (`SKIP_INGEST=1`, `INGEST_CACHE_DIR`).
- Token counts from `/metrics`, priced at Gateway list prices. `SPEND_CAP_USD` is cumulative. When caching an ingest DB, metrics are snapshotted **before** the server restart that resets counters.
- `CELLS="new:true old:true"` runs a subset (`CELLS=""` with `DECISION_CELLS` runs only decisions cells); `PRIOR_CELLS` merges earlier cell files into the summary.
- Cascade cells need `WITH_RERANKER=1` (`--features reranker`; OpenSSL headers or `OPENSSL_DIR`). Default local model: **bge-reranker-v2-m3 INT8** (~571 MB; or `REASONDB_RERANK_MODEL=bge-reranker-base` ~279 MB). Budget under ~2 GB RSS for the shared process-wide model.

### Decisions provider cells

`REASONDB_DECISION_PROVIDER` defaults to `decisions` and sends REASON's narrow decisions (traversal branch selection, evidence sufficiency, expand-gate) to a Decisions model on the AI Gateway instead of an LLM prompt. `REASONDB_MODEL` (`GATEWAY_MODEL_NEW`) still does summarisation and answers, so a decisions cell reuses the same ingested DB as the `new:*` cell. A decisions matrix run is **pending re-bench** after Gateway client fixes; publish numbers from the cells below with a live `AI_GATEWAY_API_KEY`.

**Note:** `parallel/parallel-decisions-fast` is web-grounded (it cites external sites) and is **not suitable for private corpora**. Prefer `typesafe-ai/jev-1.14.0` or `openai/gpt-6-luna-decisions` for closed corpora.

```bash
export AI_GATEWAY_API_KEY=...

# Decisions-only matrix: one cell per decision model (cascade off)
CELLS="" DECISION_CELLS="typesafe-ai/jev-1.14.0 openai/gpt-6-luna-decisions parallel/parallel-decisions-fast" \
  ./scripts/bench_llm_gateway.sh

# Baseline LLM cell vs a decisions cell, cold + warm
CELLS="new:false decisions:typesafe-ai/jev-1.14.0:false" WARM_PASS=1 ./scripts/bench_llm_gateway.sh

# Run the existing old:/new: cells with the decisions provider and a chosen model
DECISION_PROVIDER=decisions DECISION_MODEL=typesafe-ai/jev-1.14.0 CELLS="new:false" ./scripts/bench_llm_gateway.sh
```

- Cell format: `decisions:<decision-model>:<cascade>`. `DECISION_CELLS` appends `decisions:<model>:false` cells to `CELLS`. Any other `REASONDB_DECISION_*`, `REASONDB_PATH_CACHE*` or `REASONDB_SPECULATIVE_EXPANSION` variable exported in your shell is inherited by the server (see [Configuration](guides/configuration.mdx)).
- `WARM_PASS=1` (or `--warm-pass` / `REASONDB_BENCH_WARM_PASS=1` on the harness) runs every query twice on the same server without restarting. The first pass is cold; the second reuses the in-process decision cache (and path cache if `REASONDB_PATH_CACHE=true`). Both passes send `nocache=true`, so the REASON query-result cache never answers; only decision/path caches can warm up. The default (`WARM_PASS=0`) reports cold numbers only.
- The JSON report and summary add `decision_provider`, `decision_model`, `avg_stage_timings_ms` (mean of the trace `stage_timings`), `decisions` (cache hits/misses, path-cache hits/misses, calls, input tokens, estimated cost, fallbacks to the LLM), and with a warm pass `cold_latency_p50/p95_ms`, `warm_latency_p50/p95_ms`, and `warm_*` cache counters.
- Decisions cost comes from the server's per-trace `decisions.estimated_cost_usd` and is added to the cell total; the LLM cost is still priced from `/metrics` at Gateway list prices.

## Historical runs (2026-12-14)

Organised oldest → newest. Prefer [Latest conclusions](#latest-conclusions-2026-12-14) for production estimates. The **12-case** legacy subset was the earlier headline (luna **11/12**, 44 calls, query **$0.0206**, p50 **4.5 s**, ingest ~$0.24); keep it only as history.

### 1. Cascade-off, 12-case legacy (historical model comparison)

File: `benches/results/RESULTS-llm-gateway-20261213T222359Z.md`.

| Model | Cascade | Pass | LLM calls | Query cost | p50 | Escalation |
|---|---|---|---|---|---|---|
| openai/gpt-6-luna (default) | off | 11/12 | 44 | $0.0206 | 4.50 s | n/a |
| openai/gpt-4o (historical) | off | 11/12 | 44 | $0.3150 | 0.94 s | n/a |
| openai/gpt-6-luna | on (base @ 0.55) | 11/12 | 31 | $0.0132 | 9.59 s | 58.8% |
| openai/gpt-4o (historical) | on (base @ 0.55) | 11/12 | 32 | $0.2205 | 6.33 s | 70.2% |

Ingest: ~$2.98 (historical gpt-4o) / ~$0.24 (luna) for 1,927 nodes. Same 12-case pass rate; luna was ~15× cheaper on query and ~12× cheaper on ingest. Cascade cut query LLM calls ~30% vs off for the **base** reranker, at higher CPU latency.

### 2. v2-m3 INT8 @ threshold 0.55 (miscalibrated)

File: `benches/results/RESULTS-llm-gateway-20261213T225506Z.md` (cascade-on only; cascade-off rows merged from prior via `PRIOR_CELLS`).

With v2-m3 logits and threshold **0.55**, almost every candidate cleared the bar → artificial near-zero escalation (luna 0.7%). **Do not use these cascade-on costs** as a production estimate. Cascade-off rows in that file remain valid.

### 3. Calibrated v2-m3 @ 6.5 (12-case)

Files: `RESULTS-llm-gateway-20261213T232930Z.md` (luna run A), `RESULTS-llm-gateway-20261213T233921Z.md` (luna run B). Reranker scores are **raw logits**. Threshold **0.55** (kept for `bge-reranker-base`) is far too low for v2-m3. Calibration dump: `benches/results/RERANK-calibration-v2m3.md`. Helpers: `scripts/rerank_calibration/`.

| Model | Setup | Pass | LLM calls | Query cost | p50 | Escalation |
|---|---|---|---|---|---|---|
| gpt-6-luna | cascade off | 11/12 | 44 | $0.0206 | 4.50 s | n/a |
| gpt-6-luna | v2-m3 @ 6.5, run B | 11/12 | 34 | $0.0157 | 10.24 s | 73.1% |
| gpt-6-luna | v2-m3 @ 6.5, run A | 10/12 | 31 | $0.0129 | 10.18 s | 59.6% |
| gpt-4o (historical) | v2-m3 @ 6.5 | 11/12 | 49 | $0.3789 | 9.82 s | 50.6% |

Per-model defaults: **6.5** for `bge-reranker-v2-m3`, **0.55** for `bge-reranker-base` (`REASONDB_RERANK_THRESHOLD` overrides). Local footprint: v2-m3 INT8 ~571 MB download; ~1.46 GB RSS after score; p50 **637.9 ms** for 60 candidates on CPU (`RESULTS-rerank-cpu-probe.md`). Cascade-on does **not** beat cascade-off on CPU-only hosts.

Why cascade does not win here: escalation returns to base-reranker levels, every cascade-on cell is slower on CPU-only hardware, and accepting nodes by raw logit ≥ `min_confidence` (0.3) over-accepts vs the LLM. A second accept threshold (or probability calibration) is future work.

### Expanded eval (68 cases) and cache bypass

The default insurance harness loads `tutorials/data/insurance/eval/insurance_reason_eval.json`. The historical 12 queries remain as the `legacy: true` prefix (`LEGACY_ONLY=1` / `--legacy-only`).

**Query-cache note:** `POST /v1/query` accepts `"nocache": true`. The insurance bench always sets it. Matrix cells also start a fresh server process (empty in-memory cache). Within a cell queries are unique, so historical latency figures are not explained by query-cache hits within a cell.
