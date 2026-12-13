#!/usr/bin/env python3
"""HTTP API latency/throughput benchmark for a live ReasonDB server.

Does not require LLM API keys. Covers health, tables, ingest (no summaries),
document listing, tree fetch, RQL SEARCH, relations, backup, and export.

Usage:
  python3 scripts/bench_http.py [--base-url http://127.0.0.1:4444] [--json-out path]
"""

from __future__ import annotations

import argparse
import json
import os
import statistics
import sys
import time
import urllib.error
import urllib.request
from typing import Any


def request(
    method: str,
    url: str,
    body: dict[str, Any] | None = None,
    timeout: float = 60.0,
) -> tuple[int, Any, float]:
    data = None
    headers = {"Accept": "application/json"}
    if body is not None:
        data = json.dumps(body).encode("utf-8")
        headers["Content-Type"] = "application/json"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    start = time.perf_counter()
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read()
            elapsed_ms = (time.perf_counter() - start) * 1000.0
            payload: Any
            if raw:
                try:
                    payload = json.loads(raw.decode("utf-8"))
                except json.JSONDecodeError:
                    payload = raw.decode("utf-8", errors="replace")
            else:
                payload = None
            return resp.status, payload, elapsed_ms
    except urllib.error.HTTPError as e:
        elapsed_ms = (time.perf_counter() - start) * 1000.0
        raw = e.read()
        try:
            payload = json.loads(raw.decode("utf-8")) if raw else None
        except json.JSONDecodeError:
            payload = raw.decode("utf-8", errors="replace") if raw else None
        return e.code, payload, elapsed_ms


def percentile(values: list[float], p: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    if len(ordered) == 1:
        return ordered[0]
    k = (len(ordered) - 1) * (p / 100.0)
    f = int(k)
    c = min(f + 1, len(ordered) - 1)
    if f == c:
        return ordered[f]
    return ordered[f] + (ordered[c] - ordered[f]) * (k - f)


def summarize(name: str, samples_ms: list[float], ok: int, fail: int) -> dict[str, Any]:
    total = ok + fail
    elapsed_s = sum(samples_ms) / 1000.0 if samples_ms else 0.0
    qps = (ok / elapsed_s) if elapsed_s > 0 else 0.0
    return {
        "name": name,
        "ok": ok,
        "fail": fail,
        "n": total,
        "p50_ms": round(percentile(samples_ms, 50), 3),
        "p95_ms": round(percentile(samples_ms, 95), 3),
        "p99_ms": round(percentile(samples_ms, 99), 3),
        "mean_ms": round(statistics.fmean(samples_ms), 3) if samples_ms else 0.0,
        "qps": round(qps, 2),
    }


def timed_loop(fn, iterations: int) -> tuple[list[float], int, int]:
    samples: list[float] = []
    ok = 0
    fail = 0
    for _ in range(iterations):
        status, _payload, ms = fn()
        samples.append(ms)
        if 200 <= status < 300:
            ok += 1
        else:
            fail += 1
    return samples, ok, fail


def wait_job(base: str, job_id: str, timeout_s: float = 60.0) -> dict[str, Any]:
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        status, payload, _ = request("GET", f"{base}/v1/jobs/{job_id}")
        if status == 200 and isinstance(payload, dict):
            st = str(payload.get("status", "")).lower()
            if st in {"completed", "failed"}:
                return payload
        time.sleep(0.05)
    raise TimeoutError(f"job {job_id} did not finish")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base-url", default=os.environ.get("REASONDB_URL", "http://127.0.0.1:4444"))
    parser.add_argument("--iterations", type=int, default=50)
    parser.add_argument("--json-out", default="")
    args = parser.parse_args()
    base = args.base_url.rstrip("/")
    n = args.iterations

    status, health, _ = request("GET", f"{base}/health")
    if status != 200:
        print(f"ERROR: health check failed ({status}): {health}", file=sys.stderr)
        return 1

    # Isolated table for this run
    table_name = f"http_bench_{int(time.time())}"
    status, table, _ = request(
        "POST",
        f"{base}/v1/tables",
        {"name": table_name, "description": "HTTP benchmark table"},
    )
    if status not in (200, 201) or not isinstance(table, dict):
        print(f"ERROR: create table failed ({status}): {table}", file=sys.stderr)
        return 1
    table_slug = table.get("slug") or table_name

    # Seed a few documents (not timed in latency groups)
    doc_ids: list[str] = []
    for i in range(5):
        content = (
            f"# HTTP Bench Doc {i}\n\n"
            f"ReasonDB stores documents in redb and indexes them with Tantivy BM25.\n\n"
            f"## Details {i}\n\n"
            f"Tree traversal and hierarchical reasoning retrieve section {i}.\n"
        )
        status, job, _ = request(
            "POST",
            f"{base}/v1/tables/{table_slug}/ingest/text",
            {
                "title": f"HTTP Bench Doc {i}",
                "content": content,
                "generate_summaries": False,
                "chunk_strategy": "markdown_aware",
            },
        )
        if status not in (200, 201, 202) or not isinstance(job, dict):
            print(f"ERROR: ingest failed ({status}): {job}", file=sys.stderr)
            return 1
        done = wait_job(base, job["job_id"])
        if str(done.get("status", "")).lower() != "completed":
            print(f"ERROR: ingest job failed: {done}", file=sys.stderr)
            return 1
        result = done.get("result") or {}
        if result.get("document_id"):
            doc_ids.append(result["document_id"])

    if len(doc_ids) < 2:
        print("ERROR: expected at least 2 seeded documents", file=sys.stderr)
        return 1

    # Relation once
    request(
        "POST",
        f"{base}/v1/relations",
        {
            "from_document_id": doc_ids[0],
            "to_document_id": doc_ids[1],
            "relation_type": "related_to",
            "note": "http bench",
        },
    )

    results: list[dict[str, Any]] = []

    samples, ok, fail = timed_loop(lambda: request("GET", f"{base}/health"), n)
    results.append(summarize("GET /health", samples, ok, fail))

    samples, ok, fail = timed_loop(lambda: request("GET", f"{base}/v1/tables"), n)
    results.append(summarize("GET /v1/tables", samples, ok, fail))

    samples, ok, fail = timed_loop(lambda: request("GET", f"{base}/v1/documents"), n)
    results.append(summarize("GET /v1/documents", samples, ok, fail))

    doc_id = doc_ids[0]
    samples, ok, fail = timed_loop(
        lambda: request("GET", f"{base}/v1/documents/{doc_id}/tree"), n
    )
    results.append(summarize("GET /v1/documents/:id/tree", samples, ok, fail))

    samples, ok, fail = timed_loop(
        lambda: request("GET", f"{base}/v1/documents/{doc_id}/nodes"), n
    )
    results.append(summarize("GET /v1/documents/:id/nodes", samples, ok, fail))

    def rql_search():
        return request(
            "POST",
            f"{base}/v1/query",
            {"query": f"SELECT * FROM {table_slug} SEARCH 'Tantivy BM25' LIMIT 5"},
        )

    samples, ok, fail = timed_loop(rql_search, n)
    results.append(summarize("POST /v1/query SEARCH", samples, ok, fail))

    samples, ok, fail = timed_loop(
        lambda: request("GET", f"{base}/v1/documents/{doc_id}/relations"), n
    )
    results.append(summarize("GET /v1/documents/:id/relations", samples, ok, fail))

    # Lower iteration count for heavier write paths
    def ingest_one():
        body = {
            "title": f"bench-{time.time_ns()}",
            "content": "# Temp\n\nShort ingest for HTTP write latency.\n\n## A\n\nBody text.",
            "generate_summaries": False,
            "chunk_strategy": "markdown_aware",
        }
        status, job, ms_queue = request(
            "POST", f"{base}/v1/tables/{table_slug}/ingest/text", body
        )
        if status not in (200, 201, 202) or not isinstance(job, dict):
            return status, job, ms_queue
        start = time.perf_counter()
        done = wait_job(base, job["job_id"])
        ms_total = ms_queue + (time.perf_counter() - start) * 1000.0
        st = 200 if str(done.get("status", "")).lower() == "completed" else 500
        return st, done, ms_total

    samples, ok, fail = timed_loop(ingest_one, max(10, n // 5))
    results.append(summarize("POST ingest/text (complete)", samples, ok, fail))

    def backup_full():
        return request(
            "POST",
            f"{base}/v1/backup",
            {"backup_type": "full", "description": "http-bench", "verify": True},
        )

    samples, ok, fail = timed_loop(backup_full, max(5, n // 10))
    results.append(summarize("POST /v1/backup (verify)", samples, ok, fail))

    def export_json():
        # Sandboxed under the server data directory.
        name = f"bench_export_{time.time_ns()}.json"
        return request(
            "POST",
            f"{base}/v1/export",
            {"output_path": name, "format": "json", "include_nodes": True},
        )

    samples, ok, fail = timed_loop(export_json, max(5, n // 10))
    results.append(summarize("POST /v1/export", samples, ok, fail))

    report = {
        "base_url": base,
        "server_health": health,
        "iterations": n,
        "table": table_slug,
        "results": results,
    }

    print("\nReasonDB HTTP API benchmark")
    print(f"base_url={base}  iterations={n}")
    print(
        f"{'endpoint':<36} {'p50_ms':>8} {'p95_ms':>8} {'p99_ms':>8} {'mean_ms':>9} {'qps':>8} {'ok/fail':>10}"
    )
    print("-" * 100)
    for row in results:
        print(
            f"{row['name']:<36} {row['p50_ms']:8.3f} {row['p95_ms']:8.3f} {row['p99_ms']:8.3f} "
            f"{row['mean_ms']:9.3f} {row['qps']:8.2f} {row['ok']}/{row['fail']:>8}"
        )

    if args.json_out:
        os.makedirs(os.path.dirname(args.json_out) or ".", exist_ok=True)
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(report, f, indent=2)
            f.write("\n")
        print(f"\nWrote {args.json_out}")

    failed = [r for r in results if r["fail"] > 0]
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
