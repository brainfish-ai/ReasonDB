# ReasonDB LLM Gateway Benchmark

Timestamp: 20261213T233921Z

Provider: Vercel AI Gateway (`https://ai-gateway.vercel.sh/v1`)

Cases per cell: 12 (case_limit=all); spend cap: 15 USD

Accuracy is the harness's term-match pass rate (retrieved text contains >=50% of the expected terms and enough results), not a human-judged correctness score.

Costs are token counts x Vercel AI Gateway list prices (no cache discount). Query tokens come from the server's own /metrics counters (diffed across the query phase); trace-level numbers are shown for comparison.

## Query phase

| Model | Cascade | Pass (term-match) | LLM calls | Input tok | Output tok | Query cost USD | p50 s | p95 s | Escalation rate |
|---|---|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 11/12 | 44 | 120938 | 1263 | 0.3150 | 0.94 | 1.34 | n/a (cascade off) |
| openai/gpt-6-luna | off | 11/12 | 44 | 121514 | 16975 | 0.0206 | 4.50 | 5.96 | n/a (cascade off) |
| openai/gpt-4o | on | 11/12 | 49 | 136682 | 3722 | 0.3789 | 9.82 | 16.27 | 410/810 = 50.6% (per-query avg 48.8%) |
| openai/gpt-6-luna | on | 11/12 | 34 | 90780 | 13186 | 0.0157 | 10.24 | 13.30 | 495/677 = 73.1% (per-query avg 68.6%) |

## Trace-reported usage (per-query traces, for comparison)

| Model | Cascade | Traces | LLM calls | Input tok | Output tok | Server est. cost USD | Term recall avg |
|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 12 | 44 | 120938 | 1263 | 0.3150 | 88% |
| openai/gpt-6-luna | off | 12 | 44 | 121514 | 16975 | 0.0206 | 83% |
| openai/gpt-4o | on | 12 | 49 | 136682 | 3722 | 0.3789 | 84% |
| openai/gpt-6-luna | on | 12 | 34 | 90780 | 13186 | 0.0157 | 86% |

## Ingest phase (generate_summaries=true, markdown_aware)

| Model | Cascade | Nodes | Summaries | LLM calls | Input tok | Output tok | Ingest cost USD | Seconds |
|---|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 1927 | 1927 | 203 | 488620 | 175363 | 2.9752 | 132.3 |
| openai/gpt-6-luna | off | 1927 | 1927 | 203 | 482915 | 378555 | 0.2376 | 302.5 |
| openai/gpt-4o | on | 1927 | 1927 | 0 | 0 | 0 | 0.0000 | 138.4 (reused) |
| openai/gpt-6-luna | on | 1927 | 1927 | 202 | 489884 | 380882 | 0.2394 | 312.4 |

**Total estimated spend (ingest + query, gateway list price): USD 4.1824**
