# ReasonDB Benchmark Results — baseline (unmodified main)

Commit: `b5a61bc`

Measured on this cloud agent VM before pipeline cost/correctness changes. Criterion middle estimates from `benches/results/criterion-baseline-main.log`.

## Criterion microbenchmarks

| Benchmark | mean |
|---|---|
| `redb_nodes/get_nodes_by_ids_batch64` | **77.026 µs** |
| `redb_nodes/get_children_root` | **403.12 µs** |
| `redb_nodes/get_children_branch` | **10.739 µs** |
| `redb_nodes/insert_nodes_batch100` | **23.215 ms** |
| `tantivy_search/search_top10/0` | **69.411 µs** |
| `tantivy_search/search_top10/1` | **77.656 µs** |
| `tantivy_search/search_top10/2` | **83.783 µs** |
| `tantivy_search/search_top10/3` | **70.220 µs** |
| `tantivy_search/search_top10/4` | **69.817 µs** |
| `tantivy_search/search_mixed_qps_proxy` | **38.349 µs** |
| `tantivy_index/bulk_index_500_nodes` | **10.970 ms** |
| `tree_traversal/beam_search/0` | **328.87 µs** |
| `tree_traversal/beam_search/1` | **329.29 µs** |
| `tree_traversal/beam_search/2` | **301.90 µs** |
| `tree_traversal/beam_search/3` | **296.76 µs** |
| `tree_traversal/beam_search/4` | **297.53 µs** |
| `chunking_markdown_aware/doc_20_sections` | **32.518 µs** |
| `chunking_markdown_aware/doc_100_sections` | **154.40 µs** |
| `chunking_markdown_aware/doc_400_sections` | **591.80 µs** |
| `ingest_pipeline_no_llm/ingest_text_and_store_8_docs` | **9.2598 ms** |

## Live HTTP API benchmark

**Failed on unmodified main:** server panics at startup with:

```
Nesting at the root is no longer supported. Use merge instead.
```

Cause: axum 0.8 rejects `Router::nest("/", ...)` in `crates/reasondb-server/src/routes/mod.rs`. Criterion baseline above is valid; HTTP baseline deferred until nest→merge fix on the feature branch.

## LLM / insurance

No `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, or `AI_GATEWAY_API_KEY` in this environment. LLM matrix left to `scripts/bench_llm_gateway.sh` via Vercel AI Gateway on a separate machine.
