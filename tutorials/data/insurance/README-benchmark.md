# Insurance RAG benchmark

The Python script previously at `benchmark.py` has been rewritten in Rust.

```bash
# Requires a live ReasonDB server with the insurance corpus ingested AND a configured LLM.
RUSTC_WRAPPER="" cargo run --release -p reasondb-bench --bin reasondb-bench-insurance -- \
  --base-url http://127.0.0.1:4444 \
  --table aia_insurance \
  --table-id <your_table_id>
```

Do not report REASON quality numbers unless LLM API keys were present for the run.
