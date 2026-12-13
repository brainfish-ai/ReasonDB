# Local reranker CPU probe

Commit: (see git history for `rerank_cpu_probe`)
Date: 2026-12-13

## Choice

| | |
|---|---|
| Selected default | **BAAI/bge-reranker-v2-m3** (INT8 ONNX) |
| Download | `onnx-community/bge-reranker-v2-m3-ONNX` → `onnx/model_int8.onnx` **~571 MB** |
| Why not Qwen3-Reranker-0.6B | Not in fastembed; generative yes/no + chat template needs a custom `ort` path — not reliable enough for the optional CPU feature |
| Why not stock fastembed v2-m3 | FP32 ONNX is **~2.27 GB** and exceeds the ~2 GB RSS budget |
| Still available | `REASONDB_RERANK_MODEL=bge-reranker-base` (~279 MB via fastembed) |

## Measurement (`cargo run -p reasondb-core --example rerank_cpu_probe --features reranker --release`)

| Metric | Value |
|---|---|
| Candidates | 60 |
| Batch size | 8 |
| Load time | 5205.2 ms (cold download/cache open) |
| Latency p50 | **637.9 ms** |
| Latency samples (ms) | 587.9, 604.5, 608.4, 637.9, 649.4, 650.5, 671.2 |
| RSS before load | 19.1 MB |
| RSS after load | **1396.4 MB** |
| RSS after score | **1458.3 MB** (< 2 GB) |

### Criterion (`cargo bench -p reasondb-core --bench core_workloads --features reranker -- score_60_candidates`)

| Metric | Value |
|---|---|
| mean | **678.55 ms** |
| CI | [659.91 ms – 698.67 ms] |
| throughput | ~88.4 candidates/s |

Host: shared Linux cloud VM, CPU only.
