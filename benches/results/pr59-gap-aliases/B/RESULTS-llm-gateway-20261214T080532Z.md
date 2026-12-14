# ReasonDB LLM Gateway Benchmark

Timestamp: 20261214T080532Z

Provider: Vercel AI Gateway (`https://ai-gateway.vercel.sh/v1`)

Cases per cell: 68 (case_limit=all); spend cap: 15 USD

Accuracy is the harness's term-match pass rate (retrieved text contains >=50% of the expected terms and enough results), not a human-judged correctness score. Gold recall@k and optional LLM-judge are reported separately. REASON requests use nocache=true.

Costs are token counts x Vercel AI Gateway list prices (no cache discount). Query tokens come from the server's own /metrics counters (diffed across the query phase); trace-level numbers are shown for comparison.

## Query phase

| Model | Cascade | Pass (term-match) | Term recall | Gold@k | Judge | Abstain | LLM calls | Input tok | Output tok | Query cost USD | p50 s | p95 s | Escalation rate |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| openai/gpt-6-luna | off | 61/68 | 85% | 66% | 63% | 56% | 274 | 678322 | 81304 | 0.1085 | 3.67 | 5.70 | n/a (cascade off) |

## Trace-reported usage (per-query traces, for comparison)

| Model | Cascade | Traces | LLM calls | Input tok | Output tok | Server est. cost USD | Term recall avg | Cache hits |
|---|---|---|---|---|---|---|---|---|
| openai/gpt-6-luna | off | 68 | 274 | 678322 | 81304 | 0.1085 | 85% | 0 |

## Ingest phase (generate_summaries=true, markdown_aware)

| Model | Cascade | Gap aliases | Nodes | Summaries | LLM calls | Input tok | Output tok | Ingest cost USD | Seconds | Gap Q / found / aliases |
|---|---|---|---|---|---|---|---|---|---|---|
| openai/gpt-6-luna | off | on | 1927 | 1927 | 980 | 2056141 | 1091406 | 0.7513 | 895.4 | 5775 / 4273 / 12113 |

**Total estimated spend (ingest + query, gateway list price): USD 0.8598**
