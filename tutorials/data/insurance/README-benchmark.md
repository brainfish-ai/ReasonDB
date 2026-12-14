# Insurance RAG benchmark

The Python script previously at `benchmark.py` has been rewritten in Rust.

Default cases come from the reviewable eval file:

`tutorials/data/insurance/eval/insurance_reason_eval.json` (68 cases; first 12 = legacy suite).

```bash
# Requires a live ReasonDB server with the insurance corpus ingested AND a configured LLM.
RUSTC_WRAPPER="" cargo run --release -p reasondb-bench --bin reasondb-bench-insurance -- \
  --base-url http://127.0.0.1:4444 \
  --table aia_insurance \
  --table-id <your_table_id> \
  --eval-file tutorials/data/insurance/eval/insurance_reason_eval.json \
  --skip-xref

# Historical 12-case subset only
... --legacy-only

# Optional cheap LLM judge (uses AI_GATEWAY_API_KEY / REASONDB_LLM_API_KEY)
... --judge
```

Every REASON request is sent with `"nocache": true` so latency is not affected by the 5-minute query-result cache.

Gateway matrix (full cells, costs, gold/judge/abstain columns):

```bash
export AI_GATEWAY_API_KEY=...
./scripts/bench_llm_gateway.sh
LEGACY_ONLY=1 ./scripts/bench_llm_gateway.sh   # 12-case baseline
JUDGE=1 CASE_LIMIT=20 ./scripts/bench_llm_gateway.sh
```

Do not report REASON quality numbers unless LLM API keys were present for the run.
