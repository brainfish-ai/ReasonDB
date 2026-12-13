# ReasonDB LLM Gateway Benchmark

Timestamp: 20261213T222359Z

Provider: Vercel AI Gateway (`https://ai-gateway.vercel.sh/v1`)

Cases per cell: 12 (case_limit=all); spend cap: 15 USD

Accuracy is the harness's term-match pass rate (retrieved text contains >=50% of the expected terms and enough results), not a human-judged correctness score.

Costs are token counts x Vercel AI Gateway list prices (no cache discount). Query tokens come from the server's own /metrics counters (diffed across the query phase); trace-level numbers are shown for comparison.

## Query phase

| Model | Cascade | Pass (term-match) | LLM calls | Input tok | Output tok | Query cost USD | p50 s | p95 s | Escalation rate |
|---|---|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 11/12 | 44 | 120938 | 1263 | 0.3150 | 0.94 | 1.34 | n/a (cascade off) |
| openai/gpt-6-luna | off | 11/12 | 44 | 121514 | 16975 | 0.0206 | 4.50 | 5.96 | n/a (cascade off) |
| openai/gpt-6-luna | on | 11/12 | 31 | 74755 | 11420 | 0.0132 | 9.59 | 12.56 | 407/692 = 58.8% (per-query avg 59.2%) |
| openai/gpt-4o | on | 11/12 | 32 | 84649 | 889 | 0.2205 | 6.33 | 9.31 | 512/729 = 70.2% (per-query avg 70.1%) |

## Trace-reported usage (per-query traces, for comparison)

| Model | Cascade | Traces | LLM calls | Input tok | Output tok | Server est. cost USD | Term recall avg |
|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 12 | 44 | 120938 | 1263 | 0.3150 | 88% |
| openai/gpt-6-luna | off | 12 | 44 | 121514 | 16975 | 0.0206 | 83% |
| openai/gpt-6-luna | on | 12 | 31 | 74755 | 11420 | 0.0132 | 82% |
| openai/gpt-4o | on | 12 | 32 | 84649 | 889 | 0.2205 | 88% |

## Ingest phase (generate_summaries=true, markdown_aware)

| Model | Cascade | Nodes | Summaries | LLM calls | Input tok | Output tok | Ingest cost USD | Seconds |
|---|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 1927 | 1927 | 203 | 488620 | 175363 | 2.9752 | 132.3 |
| openai/gpt-6-luna | off | 1927 | 1927 | 203 | 482915 | 378555 | 0.2376 | 302.5 |
| openai/gpt-6-luna | on | 1927 | 1927 | 202 | 481626 | 376996 | 0.2367 | 290.5 |
| openai/gpt-4o | on | 1927 | 1927 | 203 | 489203 | 175598 | 2.9790 | 136.2 |

**Total estimated spend (ingest + query, gateway list price): USD 6.9977**

## Run notes

- Host: shared 8-core, 16 GB Linux box, CPU only. Binaries built with `--features reranker`; reranker is BAAI/bge-reranker-base (fastembed/ONNX), confidence threshold 0.55.
- The two cascade-off cells come from an earlier invocation of the script (timestamp 20261213T220559Z) and the two cascade-on cells from a second (20261213T222359Z). Both used the same corpus, cases and models. The first invocation's cascade-on cell was discarded: the server was OOM-killed mid-run because the reranker model was being reloaded on every query (about 4 GB RSS, 17-44 s per query). That was fixed (single shared reranker, batch size 8) before the cascade-on cells reported here. Cascade-off cells are unaffected by that fix.
- Spend: the cells above cost about USD 7.00 at list prices. Including a 3-case smoke run and the discarded OOM cell, total spend for the whole session was roughly USD 8 (cap USD 15).
- Gateway cross-check (read-only usage API, last 3 h): `openai/gpt-4o` shows 482 requests, 1,183,410 input and 353,113 output tokens, which matches this report's gpt-4o cells exactly (203+203+44+32 calls; 977,823+205,587 input tokens; 353,113 output tokens). The usage API reported cost 0 for every model (likely billing lag or credits), so dollar cost could not be confirmed. `openai/gpt-6-luna` token accounting there differs from the server's counters (59,037 input, 1,494,611 output, 1,521 requests, including smoke and discarded runs), so luna cost is only a list-price estimate from the server's own counts.
- Accuracy is the harness's term-match pass rate. All four cells fail the same case ([5] hazardous occupation / extreme sport).
