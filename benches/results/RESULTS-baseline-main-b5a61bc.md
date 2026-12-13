# ReasonDB Benchmark Results — baseline (unmodified main)

Commit: `b5a61bc`

## Criterion microbenchmarks

| Benchmark | mean |
|---|---|
| `redb_nodes/get_nodes_by_ids_batch64` | **µs** |
| `redb_nodes/get_children_root` | **µs** |
| `redb_nodes/get_children_branch` | **µs** |
| `redb_nodes/insert_nodes_batch100` | **ms** |
| `tantivy_search/search_top10/0` | **µs** |
| `tantivy_search/search_top10/1` | **µs** |
| `tantivy_search/search_top10/2` | **µs** |
| `tantivy_search/search_top10/3` | **µs** |
| `tantivy_search/search_top10/4` | **µs** |
| `tantivy_search/search_mixed_qps_proxy` | **µs** |
| `tantivy_index/bulk_index_500_nodes` | **ms** |
| `tree_traversal/beam_search/0` | **µs** |
| `tree_traversal/beam_search/1` | **µs** |
| `tree_traversal/beam_search/2` | **µs** |
| `tree_traversal/beam_search/3` | **µs** |
| `tree_traversal/beam_search/4` | **µs** |
| `chunking_markdown_aware/doc_20_sections` | **µs** |
| `chunking_markdown_aware/doc_100_sections` | **µs** |
| `chunking_markdown_aware/doc_400_sections` | **µs** |
| `ingest_pipeline_no_llm/ingest_text_and_store_8_docs` | **ms** |

## Live HTTP API benchmark

**Failed on unmodified main:** server panics at startup with:

```
Nesting at the root is no longer supported. Use merge instead.
```

Cause: axum 0.8 rejects `Router::nest("/", ...)` in `crates/reasondb-server/src/routes/mod.rs`. Criterion baseline above is valid; HTTP baseline deferred until nest→merge fix on the feature branch.

## LLM / insurance

No `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, or `GEMINI_API_KEY` in this environment. LLM matrix left to `scripts/bench_llm_gateway.sh` via Vercel AI Gateway on a separate machine.
