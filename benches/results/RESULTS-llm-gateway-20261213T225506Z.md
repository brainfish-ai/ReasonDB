# ReasonDB LLM Gateway Benchmark

Timestamp: 20261213T225506Z

Provider: Vercel AI Gateway (`https://ai-gateway.vercel.sh/v1`)

Cases per cell: 12 (case_limit=all); spend cap: 15 USD

Accuracy is the harness's term-match pass rate (retrieved text contains >=50% of the expected terms and enough results), not a human-judged correctness score.

Costs are token counts x Vercel AI Gateway list prices (no cache discount). Query tokens come from the server's own /metrics counters (diffed across the query phase); trace-level numbers are shown for comparison.

## Query phase

| Model | Cascade | Pass (term-match) | LLM calls | Input tok | Output tok | Query cost USD | p50 s | p95 s | Escalation rate |
|---|---|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 11/12 | 44 | 120938 | 1263 | 0.3150 | 0.94 | 1.34 | n/a (cascade off) |
| openai/gpt-6-luna | off | 11/12 | 44 | 121514 | 16975 | 0.0206 | 4.50 | 5.96 | n/a (cascade off) |
| openai/gpt-6-luna | on | 11/12 | 4 | 2546 | 530 | 0.0005 | 6.77 | 11.22 | 5/727 = 0.7% (per-query avg 0.7%) |
| openai/gpt-4o | on | 10/12 | 5 | 5365 | 93 | 0.0143 | 6.11 | 8.09 | 24/730 = 3.3% (per-query avg 3.4%) |

## Trace-reported usage (per-query traces, for comparison)

| Model | Cascade | Traces | LLM calls | Input tok | Output tok | Server est. cost USD | Term recall avg |
|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 12 | 44 | 120938 | 1263 | 0.3150 | 88% |
| openai/gpt-6-luna | off | 12 | 44 | 121514 | 16975 | 0.0206 | 83% |
| openai/gpt-6-luna | on | 12 | 4 | 2546 | 530 | 0.0005 | 85% |
| openai/gpt-4o | on | 12 | 5 | 5365 | 93 | 0.0143 | 82% |

## Ingest phase (generate_summaries=true, markdown_aware)

| Model | Cascade | Nodes | Summaries | LLM calls | Input tok | Output tok | Ingest cost USD | Seconds |
|---|---|---|---|---|---|---|---|---|
| openai/gpt-4o | off | 1927 | 1927 | 203 | 488620 | 175363 | 2.9752 | 132.3 |
| openai/gpt-6-luna | off | 1927 | 1927 | 203 | 482915 | 378555 | 0.2376 | 302.5 |
| openai/gpt-6-luna | on | 1927 | 1927 | 202 | 484569 | 373730 | 0.2353 | 288.6 |
| openai/gpt-4o | on | 1927 | 1927 | 203 | 485387 | 171445 | 2.9279 | 138.4 |

**Total estimated spend (ingest + query, gateway list price): USD 6.7265**
