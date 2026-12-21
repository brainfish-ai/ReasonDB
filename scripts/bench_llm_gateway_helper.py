#!/usr/bin/env python3
"""Helpers for scripts/bench_llm_gateway.sh (stdlib only).

  ingest   create the insurance table and ingest tutorials/data/insurance/*.txt via the job API
  metrics  snapshot reasondb_llm_* counters from /metrics as JSON
  cost     price a token snapshot with live Vercel AI Gateway list prices (key via env only)
"""
import json, os, re, sys, time, urllib.request, urllib.error

def http(method, url, body=None, headers=None, timeout=600):
    data = json.dumps(body).encode() if body is not None else None
    h = {"content-type": "application/json"}
    h.update(headers or {})
    req = urllib.request.Request(url, data=data, method=method, headers=h)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as r:
            return r.status, r.read().decode()
    except urllib.error.HTTPError as e:
        return e.code, e.read().decode()

def metrics_snapshot(base):
    st, txt = http("GET", base + "/metrics")
    calls = in_tok = out_tok = 0.0
    gap_questions = gap_found = gap_aliases = 0.0
    for line in txt.splitlines():
        if line.startswith("#"):
            continue
        m = re.match(
            r'^(reasondb_llm_calls_total|reasondb_llm_tokens_total|reasondb_gap_questions_total|'
            r'reasondb_gap_found_total|reasondb_gap_aliases_added_total)'
            r'(?:\{(.*)\})?\s+([0-9.eE+-]+)$',
            line,
        )
        if not m:
            continue
        name, labels, val = m.group(1), m.group(2) or "", float(m.group(3))
        if name == "reasondb_llm_calls_total":
            calls += val
        elif name == "reasondb_llm_tokens_total":
            if 'type="input"' in labels:
                in_tok += val
            elif 'type="output"' in labels:
                out_tok += val
        elif name == "reasondb_gap_questions_total":
            gap_questions += val
        elif name == "reasondb_gap_found_total":
            gap_found += val
        elif name == "reasondb_gap_aliases_added_total":
            gap_aliases += val
    return {
        "calls": int(calls),
        "input_tokens": int(in_tok),
        "output_tokens": int(out_tok),
        "gap_questions": int(gap_questions),
        "gap_found": int(gap_found),
        "gap_aliases_added": int(gap_aliases),
    }

def cmd_ingest(a):
    base, name, data_dir, strategy = a[0], a[1], a[2], a[3]
    summaries = (a[4] if len(a) > 4 else "true") == "true"
    st, txt = http("POST", base + "/v1/tables", {"name": name, "slug": name,
        "description": "AIA Australia life insurance product disclosure statements and policy documents covering TPD, income protection, trauma cover, waiting periods, benefit periods and premium structures."})
    if st >= 300:
        sys.exit(f"create table failed {st}: {txt[:300]}")
    table = json.loads(txt)
    tid = table["id"]
    docs = json.load(open(os.path.join(data_dir, "manifest.json")))
    t0 = time.time()
    jobs = []
    for d in docs:
        path = os.path.join(data_dir, d["slug"] + ".txt")
        content = open(path, encoding="utf-8", errors="replace").read()
        st, txt = http("POST", f"{base}/v1/tables/{tid}/ingest/text", {
            "title": d["title"], "content": content,
            "generate_summaries": summaries, "chunk_strategy": strategy,
            "metadata": {"policy": d["policy"], "year": d["year"], "type": d["type"]}})
        if st >= 300:
            sys.exit(f"ingest {d['slug']} failed {st}: {txt[:300]}")
        jobs.append((d["slug"], json.loads(txt)["job_id"]))
    stats = {}
    pending = dict(jobs)
    while pending:
        if time.time() - t0 > 3000:
            sys.exit("ingest timeout")
        for slug, jid in list(pending.items()):
            st, txt = http("GET", f"{base}/v1/jobs/{jid}")
            j = json.loads(txt)
            if j.get("status") == "completed":
                stats[slug] = j["result"]["stats"] | {"nodes": j["result"]["total_nodes"]}
                del pending[slug]
            elif j.get("status") == "failed":
                sys.exit(f"job {slug} failed: {j.get('error')}")
        time.sleep(2)
    print(json.dumps({"table_id": tid, "table": name, "ingest_seconds": round(time.time() - t0, 1), "docs": stats}))

def cmd_metrics(a):
    print(json.dumps(metrics_snapshot(a[0])))

def gateway_price(model):
    key = os.environ.get("AI_GATEWAY_API_KEY") or os.environ.get("VERCEL_TEAM_TOKEN")
    st, txt = http("GET", "https://ai-gateway.vercel.sh/v1/models", headers={"authorization": "Bearer " + key}, timeout=60)
    for m in json.loads(txt)["data"]:
        if m["id"] == model:
            p = m["pricing"]
            return float(p["input"]), float(p["output"])
    raise SystemExit("model not in gateway list: " + model)

def cmd_cost(a):
    model, tin, tout = a[0], int(a[1]), int(a[2])
    pi, po = gateway_price(model)
    print(f"{tin * pi + tout * po:.6f}")

def cmd_cell(a):
    bench, ing, m1, m2, model, cascade, out = a[:7]
    reused = len(a) > 7 and a[7] == '1'
    arg_dprov = a[9] if len(a) > 9 else ''
    arg_dmodel = a[10] if len(a) > 10 else ''
    b = json.load(open(bench))
    i = json.load(open(ing))
    s1, s2 = json.load(open(m1)), json.load(open(m2))
    # Ingest usage: from the pre-restart snapshot when given (server restarts reset counters), else m1.
    ing_m = json.load(open(a_ing)) if (a_ing := (a[8] if len(a) > 8 else '')) else s1
    gap_aliases = len(a) > 11 and a[11] == '1'
    pi, po = gateway_price(model)
    q_in, q_out = s2["input_tokens"] - s1["input_tokens"], s2["output_tokens"] - s1["output_tokens"]
    q_calls = s2["calls"] - s1["calls"]
    dec = b.get("decisions") or {}
    decision_provider = dec.get("provider") or arg_dprov or "llm"
    decision_model = (dec.get("model") or arg_dmodel or None) if decision_provider == "decisions" else None
    # Decisions calls are billed by the decisions model; the server's per-trace estimate is the only source.
    decision_cost = dec.get("estimated_cost_usd") or 0.0
    cell = {
        "model": model, "cascade": cascade == "true",
        "gap_aliases": gap_aliases,
        "decision_provider": decision_provider, "decision_model": decision_model,
        "cases": b.get("cases"), "passed": b.get("passed"),
        "term_recall_avg": b.get("term_recall_avg"),
        "gold_recall_at_k_avg": b.get("gold_recall_at_k_avg"),
        "judge_score_avg": b.get("judge_score_avg"),
        "abstention_accuracy": b.get("abstention_accuracy"),
        "cache_hits": b.get("cache_hits"),
        "nocache": b.get("nocache"),
        "p50_ms": b.get("latency_p50_ms"), "p95_ms": b.get("latency_p95_ms"),
        "trace_llm_calls": b.get("llm_calls"), "trace_input_tokens": b.get("input_tokens"),
        "trace_output_tokens": b.get("output_tokens"), "trace_est_cost_usd": b.get("estimated_cost_usd"),
        "traces_fetched": b.get("traces_fetched"),
        "metrics_query_calls": q_calls, "metrics_query_input_tokens": q_in, "metrics_query_output_tokens": q_out,
        "query_cost_usd_gateway_list": q_in * pi + q_out * po,
        "ingest_calls": ing_m["calls"], "ingest_input_tokens": ing_m["input_tokens"], "ingest_output_tokens": ing_m["output_tokens"],
        "ingest_cost_usd_gateway_list": ing_m["input_tokens"] * pi + ing_m["output_tokens"] * po,
        "ingest_seconds": i.get("ingest_seconds"),
        "ingest_reused": reused,
        "ingest_nodes": sum(d.get("nodes", 0) for d in i["docs"].values()),
        "ingest_summaries": sum(d.get("summaries_generated", 0) for d in i["docs"].values()),
        "gap_questions": ing_m.get("gap_questions", 0),
        "gap_found": ing_m.get("gap_found", 0),
        "gap_aliases_added": ing_m.get("gap_aliases_added", 0),
        "rerank_candidates": b.get("rerank_candidates"), "rerank_escalated": b.get("rerank_escalated"),
        "escalation_rate": b.get("escalation_rate"),
        "escalation_rate_per_query_avg": b.get("escalation_rate_per_query_avg"),
        "xref_avg_primary": b.get("xref_avg_primary"), "xref_avg_combined": b.get("xref_avg_combined"),
        "avg_stage_timings_ms": b.get("avg_stage_timings_ms"),
        "decisions": dec or None,
        "decision_cost_usd_server_est": decision_cost,
        "decision_cache_hits": dec.get("cache_hits"), "decision_cache_misses": dec.get("cache_misses"),
        "decision_cache_hit_rate": dec.get("cache_hit_rate"),
        "path_cache_hits": dec.get("path_cache_hits"), "path_cache_misses": dec.get("path_cache_misses"),
        "decision_calls": dec.get("calls"), "decision_input_tokens": dec.get("input_tokens"),
        "decision_fallback_queries": dec.get("fallback_to_llm_queries"),
        "warm_pass": bool(b.get("warm_pass")),
        "cold_p50_ms": b.get("cold_latency_p50_ms", b.get("latency_p50_ms")),
        "cold_p95_ms": b.get("cold_latency_p95_ms", b.get("latency_p95_ms")),
        "warm_p50_ms": b.get("warm_latency_p50_ms"), "warm_p95_ms": b.get("warm_latency_p95_ms"),
        "warm_decision_cache_hits": b.get("warm_decision_cache_hits"),
        "warm_decision_cache_misses": b.get("warm_decision_cache_misses"),
        "warm_path_cache_hits": b.get("warm_path_cache_hits"),
        "warm_path_cache_misses": b.get("warm_path_cache_misses"),
        "warm_avg_stage_timings_ms": b.get("warm_avg_stage_timings_ms"),
        "warm_decisions": b.get("warm_decisions"),
    }
    cell["total_cost_usd_gateway_list"] = cell["query_cost_usd_gateway_list"] + cell["ingest_cost_usd_gateway_list"] + decision_cost
    json.dump(cell, open(out, "w"), indent=2)
    print(f"{cell['total_cost_usd_gateway_list']:.6f}")

def f(x, nd=2):
    return "n/a" if x is None else f"{x:.{nd}f}"

def esc_str(c):
    if not c["cascade"]:
        return "n/a (cascade off)"
    if not c["rerank_candidates"]:
        return "no cascade traces"
    r = c["escalation_rate"] * 100
    q = (c["escalation_rate_per_query_avg"] or 0) * 100
    return f"{c['rerank_escalated']}/{c['rerank_candidates']} = {r:.1f}% (per-query avg {q:.1f}%)"

def dec_str(c):
    if c.get("decision_provider") == "decisions":
        return f"decisions ({c.get('decision_model') or '?'})"
    return "llm"

STAGES = ["bm25_ms", "rerank_ms", "llm_traversal_ms", "decisions_ms", "expansion_ms", "answer_ms", "ranking_ms", "structural_ms"]

def stage_row(label, st):
    return f"| {label} | " + " | ".join(f(st.get(k), 0) for k in STAGES) + " |"

def cases_str(cells):
    return ",".join(sorted({str(c["cases"]) for c in cells}))

def cmd_summary(a):
    out, ts, case_limit, cap = a[0], a[1], a[2], a[3]
    cells = [json.load(open(p)) for p in a[4:]]
    BT = chr(96)
    L = ["# ReasonDB LLM Gateway Benchmark", "", f"Timestamp: {ts}", "",
         f"Provider: Vercel AI Gateway ({BT}https://ai-gateway.vercel.sh/v1{BT})", "",
         f"Cases per cell: {cases_str(cells)} (case_limit={case_limit or 'all'}); spend cap: {cap or 'none'} USD", "",
         "Accuracy is the harness's term-match pass rate (retrieved text contains >=50% of the expected terms and enough results), not a human-judged correctness score. Gold recall@k and optional LLM-judge are reported separately. REASON requests use nocache=true.", "",
         "Costs are token counts x Vercel AI Gateway list prices (no cache discount). Query tokens come from the server's own /metrics counters (diffed across the query phase); trace-level numbers are shown for comparison.", "",
         "## Query phase", "",
         "| Model | Decisions | Cascade | Pass (term-match) | Term recall | Gold@k | Judge | Abstain | LLM calls | Input tok | Output tok | Query cost USD | p50 s | p95 s | Escalation rate |",
         "|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|"]
    for c in cells:
        L.append(
            f"| {c['model']} | {dec_str(c)} | {'on' if c['cascade'] else 'off'} | {c['passed']}/{c['cases']} | "
            f"{f((c.get('term_recall_avg') or 0) * 100, 0)}% | {f((c.get('gold_recall_at_k_avg') or 0) * 100, 0)}% | "
            f"{(f((c.get('judge_score_avg') or 0) * 100, 0) + '%') if c.get('judge_score_avg') is not None else 'n/a'} | "
            f"{(f((c.get('abstention_accuracy') or 0) * 100, 0) + '%') if c.get('abstention_accuracy') is not None else 'n/a'} | "
            f"{c['metrics_query_calls']} | {c['metrics_query_input_tokens']} | {c['metrics_query_output_tokens']} | "
            f"{c['query_cost_usd_gateway_list']:.4f} | {f((c['p50_ms'] or 0)/1000)} | {f((c['p95_ms'] or 0)/1000)} | {esc_str(c)} |"
        )
    L += ["", "## Trace-reported usage (per-query traces, for comparison)", "",
          "| Model | Cascade | Traces | LLM calls | Input tok | Output tok | Server est. cost USD | Term recall avg | Cache hits |",
          "|---|---|---|---|---|---|---|---|---|"]
    for c in cells:
        L.append(
            f"| {c['model']} | {'on' if c['cascade'] else 'off'} | {c['traces_fetched']} | {c['trace_llm_calls']} | "
            f"{c['trace_input_tokens']} | {c['trace_output_tokens']} | {f(c['trace_est_cost_usd'], 4)} | "
            f"{f((c['term_recall_avg'] or 0) * 100, 0)}% | {c.get('cache_hits', 0)} |"
        )
    dec_cells = [c for c in cells if c.get("decisions")]
    if dec_cells:
        L += ["", "## Decision provider (per-query trace aggregates, cold pass)", "",
              "| Model | Decisions | Cascade | Decision calls | Input tok | Cache hits | Cache misses | Hit rate | Path hits | Path misses | Fallback to LLM (queries) | Server est. cost USD |",
              "|---|---|---|---|---|---|---|---|---|---|---|---|"]
        for c in dec_cells:
            hr = c.get("decision_cache_hit_rate")
            L.append(
                f"| {c['model']} | {dec_str(c)} | {'on' if c['cascade'] else 'off'} | {c.get('decision_calls')} | {c.get('decision_input_tokens')} | "
                f"{c.get('decision_cache_hits')} | {c.get('decision_cache_misses')} | {'n/a' if hr is None else f'{hr * 100:.0f}%'} | "
                f"{c.get('path_cache_hits')} | {c.get('path_cache_misses')} | {c.get('decision_fallback_queries')} | {f(c.get('decision_cost_usd_server_est'), 4)} |"
            )
    stage_cells = [c for c in cells if c.get("avg_stage_timings_ms")]
    if stage_cells:
        L += ["", "## Avg stage timings (ms per query, cold pass)", "",
              "| Cell | " + " | ".join(STAGES) + " |", "|---|" + "---|" * len(STAGES)]
        for c in stage_cells:
            L.append(stage_row(f"{c['model']} / {dec_str(c)} / cascade {'on' if c['cascade'] else 'off'}", c["avg_stage_timings_ms"]))
    warm_cells = [c for c in cells if c.get("warm_pass")]
    if warm_cells:
        L += ["", "## Cold vs warm pass (same server, no restart; query-result cache still bypassed)", "",
              "| Model | Decisions | Cascade | Cold p50 s | Cold p95 s | Warm p50 s | Warm p95 s | Warm decision cache hits | Warm misses | Warm path hits | Warm path misses |",
              "|---|---|---|---|---|---|---|---|---|---|---|"]
        for c in warm_cells:
            L.append(
                f"| {c['model']} | {dec_str(c)} | {'on' if c['cascade'] else 'off'} | "
                f"{f((c.get('cold_p50_ms') or 0)/1000)} | {f((c.get('cold_p95_ms') or 0)/1000)} | "
                f"{f((c.get('warm_p50_ms') or 0)/1000)} | {f((c.get('warm_p95_ms') or 0)/1000)} | "
                f"{c.get('warm_decision_cache_hits')} | {c.get('warm_decision_cache_misses')} | "
                f"{c.get('warm_path_cache_hits')} | {c.get('warm_path_cache_misses')} |"
            )
        wst = [c for c in warm_cells if c.get("warm_avg_stage_timings_ms")]
        if wst:
            L += ["", "Warm-pass avg stage timings (ms per query):", "",
                  "| Cell | " + " | ".join(STAGES) + " |", "|---|" + "---|" * len(STAGES)]
            for c in wst:
                L.append(stage_row(f"{c['model']} / {dec_str(c)} / cascade {'on' if c['cascade'] else 'off'}", c["warm_avg_stage_timings_ms"]))
    L += ["", "## Ingest phase (generate_summaries=true, markdown_aware)", "",
          "| Model | Cascade | Gap aliases | Nodes | Summaries | LLM calls | Input tok | Output tok | Ingest cost USD | Seconds | Gap Q / found / aliases |",
          "|---|---|---|---|---|---|---|---|---|---|---|"]
    for c in cells:
        gap_on = "on" if c.get("gap_aliases") else "off"
        gap_counts = f"{c.get('gap_questions', 0)} / {c.get('gap_found', 0)} / {c.get('gap_aliases_added', 0)}"
        L.append(
            f"| {c['model']} | {'on' if c['cascade'] else 'off'} | {gap_on} | {c['ingest_nodes']} | "
            f"{c['ingest_summaries']} | {c['ingest_calls']} | {c['ingest_input_tokens']} | "
            f"{c['ingest_output_tokens']} | {c['ingest_cost_usd_gateway_list']:.4f} | "
            f"{f(c['ingest_seconds'], 1)}{' (reused)' if c.get('ingest_reused') else ''} | {gap_counts} |"
        )
    tot = sum(c["total_cost_usd_gateway_list"] for c in cells)
    L += ["", f"**Total estimated spend (ingest + query, gateway list price; decisions cells include the server's per-trace decision cost estimate): USD {tot:.4f}**", ""]
    open(out, "w").write("\n".join(L))
    print(f"{tot:.6f}")

if __name__ == "__main__":
    {"ingest": cmd_ingest, "metrics": cmd_metrics, "cost": cmd_cost, "cell": cmd_cell, "summary": cmd_summary}[sys.argv[1]](sys.argv[2:])
