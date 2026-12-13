#!/usr/bin/env bash
# Run the insurance REASON quality/latency matrix through Vercel AI Gateway.
#
# Designed to run on a machine that has AI_GATEWAY_API_KEY (or VERCEL_TEAM_TOKEN).
# This cloud agent environment typically does NOT have that key — leave results
# under benches/results/ for the operator to collect.
#
# Matrix (default):
#   - model=openai/gpt-4o          cascade=off   (legacy default)
#   - model=<new cheap default>    cascade=off
#   - model=<new cheap default>    cascade=on
#   - model=openai/gpt-4o          cascade=on
#
# Usage:
#   export AI_GATEWAY_API_KEY=...
#   ./scripts/bench_llm_gateway.sh
#   CASE_LIMIT=3 SPEND_CAP_USD=1.00 ./scripts/bench_llm_gateway.sh
#
# Environment:
#   AI_GATEWAY_API_KEY / VERCEL_TEAM_TOKEN  required
#   GATEWAY_MODEL_NEW   default openai/gpt-6-luna (ReasonDB cheap default)
#   GATEWAY_MODEL_OLD   default openai/gpt-4o
#   CASE_LIMIT          max insurance cases (default: all)
#   SPEND_CAP_USD       abort matrix early if estimated spend exceeds this
#   PORT                server port (default 4455)
#   SKIP_BUILD=1        skip cargo build
#   SKIP_INGEST=1       reuse already-ingested table

set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

export RUSTC_WRAPPER="${RUSTC_WRAPPER:-}"

KEY="${AI_GATEWAY_API_KEY:-${VERCEL_TEAM_TOKEN:-}}"
if [[ -z "$KEY" ]]; then
  echo "ERROR: set AI_GATEWAY_API_KEY or VERCEL_TEAM_TOKEN" >&2
  exit 1
fi

MODEL_NEW="${GATEWAY_MODEL_NEW:-openai/gpt-6-luna}"
MODEL_OLD="${GATEWAY_MODEL_OLD:-openai/gpt-4o}"
PORT="${PORT:-4455}"
BASE_URL="http://127.0.0.1:${PORT}"
OUT_DIR="${OUT_DIR:-$ROOT/benches/results}"
DB_DIR="${DB_DIR:-/tmp/reasondb-gateway-bench}"
TABLE="${TABLE:-aia_insurance}"
TABLE_ID="${TABLE_ID:-tbl_93301215}"
CASE_LIMIT="${CASE_LIMIT:-}"
SPEND_CAP_USD="${SPEND_CAP_USD:-}"
TS="$(date -u +%Y%m%dT%H%M%SZ)"
SUMMARY="$OUT_DIR/RESULTS-llm-gateway-$TS.md"
mkdir -p "$OUT_DIR" "$DB_DIR"

echo "==> Building release binaries"
if [[ "${SKIP_BUILD:-0}" != "1" ]]; then
  # WITH_RERANKER=1 enables the fastembed cross-encoder; otherwise cascade uses lexical fallback.
  if [[ "${WITH_RERANKER:-0}" == "1" ]]; then
    cargo build --release -p reasondb-cli -p reasondb-server -p reasondb-bench --features reranker
  else
    cargo build --release -p reasondb-cli -p reasondb-server -p reasondb-bench
  fi
fi

cleanup() {
  if [[ -n "${SERVER_PID:-}" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
}
trap cleanup EXIT

start_server() {
  local model="$1"
  local cascade="$2"
  cleanup || true
  rm -rf "$DB_DIR/data"
  mkdir -p "$DB_DIR/data"

  REASONDB_HOST=127.0.0.1 \
  REASONDB_PORT="$PORT" \
  REASONDB_PATH="$DB_DIR/data/reasondb.redb" \
  REASONDB_LLM_PROVIDER=gateway \
  REASONDB_LLM_API_KEY="$KEY" \
  REASONDB_MODEL="$model" \
  REASONDB_CHUNK_STRATEGY=markdown_aware \
  REASONDB_RERANK_CASCADE="$cascade" \
  REASONDB_RATE_LIMIT_RPM=100000 \
  REASONDB_RATE_LIMIT_RPH=1000000 \
  REASONDB_RATE_LIMIT_BURST=10000 \
  AI_GATEWAY_API_KEY="$KEY" \
  ./target/release/reasondb serve \
    --host 127.0.0.1 --port "$PORT" \
    --db-path "$DB_DIR/data/reasondb.redb" \
    >"$DB_DIR/server-$model-cascade$cascade.log" 2>&1 &
  SERVER_PID=$!

  for _ in $(seq 1 60); do
    if curl -sf "$BASE_URL/health" >/dev/null; then
      return 0
    fi
    sleep 0.5
  done
  echo "ERROR: server failed to start; see $DB_DIR/server-$model-cascade$cascade.log" >&2
  exit 1
}

ingest_insurance() {
  if [[ "${SKIP_INGEST:-0}" == "1" ]]; then
    echo "==> Skipping ingest (SKIP_INGEST=1)"
    return 0
  fi
  echo "==> Ingesting insurance tutorial data into $TABLE"
  # Prefer seed helper if present; otherwise curl ingest endpoints.
  if [[ -x ./target/release/reasondb-seed-docs ]]; then
    ./target/release/reasondb-seed-docs \
      --base-url "$BASE_URL" \
      --table "$TABLE" \
      --table-id "$TABLE_ID" \
      --dir tutorials/data/insurance || true
  fi
  # Ensure table exists
  curl -sf -X POST "$BASE_URL/v1/tables" \
    -H 'content-type: application/json' \
    -d "{\"name\":\"$TABLE\",\"id\":\"$TABLE_ID\"}" >/dev/null 2>&1 || true

  shopt -s nullglob
  local files=(tutorials/data/insurance/*.{md,txt,pdf,html} tutorials/data/insurance/**/*.{md,txt,pdf,html})
  if [[ ${#files[@]} -eq 0 ]]; then
    files=(tutorials/data/insurance/*)
  fi
  for f in "${files[@]}"; do
    [[ -f "$f" ]] || continue
    case "$f" in
      *.md|*.txt|*.pdf|*.html|*.htm) ;;
      *) continue ;;
    esac
    curl -sf -X POST "$BASE_URL/v1/documents/upload?table_id=$TABLE_ID" \
      -F "file=@${f}" \
      -F "chunk_strategy=markdown_aware" \
      -F "generate_summaries=true" >/dev/null || \
    curl -sf -X POST "$BASE_URL/v1/ingest/file" \
      -F "file=@${f}" \
      -F "table_id=$TABLE_ID" \
      -F "chunk_strategy=markdown_aware" >/dev/null || true
  done
  # Wait for jobs to drain
  sleep 5
  for _ in $(seq 1 120); do
    pending="$(curl -sf "$BASE_URL/v1/jobs?status=pending" 2>/dev/null | grep -c '"id"' || true)"
    running="$(curl -sf "$BASE_URL/v1/jobs?status=running" 2>/dev/null | grep -c '"id"' || true)"
    if [[ "${pending:-0}" == "0" && "${running:-0}" == "0" ]]; then
      break
    fi
    sleep 2
  done
}

run_one() {
  local model="$1"
  local cascade="$2"
  local tag="model-$(echo "$model" | tr '/' '_')-cascade-${cascade}"
  local json_out="$OUT_DIR/insurance-$TS-$tag.json"
  local md_out="$OUT_DIR/insurance-$TS-$tag.md"

  echo "==> Matrix cell: model=$model cascade=$cascade"
  start_server "$model" "$cascade"
  ingest_insurance

  local extra=()
  if [[ -n "$CASE_LIMIT" ]]; then
    extra+=(--case-limit "$CASE_LIMIT")
  fi

  # Prefer insurance bench flags if present; fall back to positional-less run.
  set +e
  ./target/release/reasondb-bench-insurance \
    --base-url "$BASE_URL" \
    --table "$TABLE" \
    --table-id "$TABLE_ID" \
    --json-out "$json_out" \
    "${extra[@]}" \
    | tee "$OUT_DIR/insurance-$TS-$tag.txt"
  local rc=${PIPESTATUS[0]}
  set -e

  {
    echo "## $tag"
    echo
    echo "- model: \`$model\`"
    echo "- cascade: \`$cascade\`"
    echo "- exit: $rc"
    echo "- json: \`$json_out\`"
    echo
    if [[ -f "$json_out" ]]; then
      python3 - "$json_out" <<'PY' || true
import json,sys
p=sys.argv[1]
try:
  d=json.load(open(p))
except Exception as e:
  print(f"(could not parse json: {e})")
  raise SystemExit
# Best-effort field extraction across harness versions
def g(*keys, default=None):
  cur=d
  for k in keys:
    if isinstance(cur, dict) and k in cur: cur=cur[k]
    else: return default
  return cur
acc = g('accuracy') or g('summary','accuracy') or g('pass_rate')
calls = g('llm_calls') or g('summary','llm_calls') or g('total_llm_calls')
tin = g('input_tokens') or g('summary','input_tokens') or g('tokens','input')
tout = g('output_tokens') or g('summary','output_tokens') or g('tokens','output')
cost = g('estimated_cost_usd') or g('summary','estimated_cost_usd')
p50 = g('latency_p50_ms') or g('summary','p50_ms') or g('p50_ms')
p95 = g('latency_p95_ms') or g('summary','p95_ms') or g('p95_ms')
print(f"| accuracy | {acc} |")
print(f"| llm_calls | {calls} |")
print(f"| input_tokens | {tin} |")
print(f"| output_tokens | {tout} |")
print(f"| estimated_cost_usd | {cost} |")
print(f"| p50_ms | {p50} |")
print(f"| p95_ms | {p95} |")
PY
    fi
    echo
  } >>"$SUMMARY"

  if [[ -n "$SPEND_CAP_USD" && -f "$json_out" ]]; then
    set +e
    python3 - "$json_out" "$SPEND_CAP_USD" <<'PY'
import json,sys
d=json.load(open(sys.argv[1]))
cap=float(sys.argv[2])
cost=d.get('estimated_cost_usd') or (d.get('summary') or {}).get('estimated_cost_usd') or 0
if float(cost or 0) > cap:
  print(f"SPEND CAP EXCEEDED: {cost} > {cap}", flush=True)
  raise SystemExit(42)
PY
    local spend_rc=$?
    set -e
    if [[ $spend_rc -eq 42 ]]; then
      echo "Aborting matrix: spend cap exceeded" >&2
      exit 42
    fi
  fi
}

{
  echo "# ReasonDB LLM Gateway Benchmark"
  echo
  echo "Timestamp: $TS"
  echo
  echo "Provider: Vercel AI Gateway (\`https://ai-gateway.vercel.sh/v1\`)"
  echo
  echo "| Cell | Notes |"
  echo "|---|---|"
  echo "| old default | \`$MODEL_OLD\` |"
  echo "| new default | \`$MODEL_NEW\` |"
  echo "| cascade | REASONDB_RERANK_CASCADE on/off |"
  if [[ -n "$CASE_LIMIT" ]]; then echo "| case_limit | $CASE_LIMIT |"; fi
  if [[ -n "$SPEND_CAP_USD" ]]; then echo "| spend_cap_usd | $SPEND_CAP_USD |"; fi
  echo
} >"$SUMMARY"

run_one "$MODEL_OLD" "false"
run_one "$MODEL_NEW" "false"
run_one "$MODEL_NEW" "true"
run_one "$MODEL_OLD" "true"

echo "==> Done. Summary: $SUMMARY"
echo "$SUMMARY"
