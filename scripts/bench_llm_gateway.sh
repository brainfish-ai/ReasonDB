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
#   CASE_LIMIT          max insurance cases (default: all of the 68+ eval file)
#   LEGACY_ONLY=1       only the historical 12-case subset
#   JUDGE=1             enable optional cheap LLM-judge scores
#   SPEND_CAP_USD       abort matrix early if estimated spend exceeds this
#   PORT                server port (default 4455)
#   SKIP_BUILD=1        skip cargo build
#   SKIP_INGEST=1       reuse a previously ingested DB for each model (see INGEST_CACHE_DIR).
#                       Falls back to a fresh ingest, which is then cached, when the model has
#                       no cached DB. Reused cells report 0 ingest cost.
#   INGEST_CACHE_DIR    per-model ingested DB cache (default /workspace/reasondb-bench-ingest-cache).
#                       Every fresh ingest is saved here as <model>/{reasondb.redb,ingest.json}.
#                       Set SAVE_INGEST=0 to disable saving.
#   CELLS              space-separated cells: old|new : cascade(true|false) [:gap]
#                       Example: CELLS="new:false:gap" enables REASONDB_GAP_ALIASES=1 for that cell.
#                       Gap cells use a separate ingest cache suffix so aliases do not collide.
#
# The insurance harness always sends nocache=true so p50/p95 are not inflated by
# query-cache hits. Fresh server processes per cell already start with an empty cache.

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
INGEST_CACHE_DIR="${INGEST_CACHE_DIR:-/workspace/reasondb-bench-ingest-cache}"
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

# start_server MODEL CASCADE GAP [keep]: "keep" reuses the DB already in $DB_DIR/data instead of wiping it.
# GAP is 0/1 and controls REASONDB_GAP_ALIASES for that server process.
start_server() {
  local model="$1"
  local cascade="$2"
  local gap="${3:-0}"
  local keep="${4:-}"
  cleanup || true
  if [[ "$keep" != "keep" ]]; then
    rm -rf "$DB_DIR/data"
  fi
  mkdir -p "$DB_DIR/data"

  REASONDB_HOST=127.0.0.1 \
  REASONDB_PORT="$PORT" \
  REASONDB_PATH="$DB_DIR/data/reasondb.redb" \
  REASONDB_LLM_PROVIDER=gateway \
  REASONDB_LLM_API_KEY="$KEY" \
  REASONDB_MODEL="$model" \
  REASONDB_CHUNK_STRATEGY=markdown_aware \
  REASONDB_RERANK_CASCADE="$cascade" \
  REASONDB_GAP_ALIASES="$gap" \
  REASONDB_RATE_LIMIT_RPM=100000 \
  REASONDB_RATE_LIMIT_RPH=1000000 \
  REASONDB_RATE_LIMIT_BURST=10000 \
  AI_GATEWAY_API_KEY="$KEY" \
  ./target/release/reasondb serve \
    --host 127.0.0.1 --port "$PORT" \
    --db-path "$DB_DIR/data/reasondb.redb" \
    >"$DB_DIR/server-${model//\//_}-cascade${cascade}-gap${gap}.log" 2>&1 &
  SERVER_PID=$!

  for _ in $(seq 1 60); do
    if curl -sf "$BASE_URL/health" >/dev/null; then
      return 0
    fi
    sleep 0.5
  done
  echo "ERROR: server failed to start; see $DB_DIR/server-${model//\//_}-cascade${cascade}-gap${gap}.log" >&2
  exit 1
}

CELL_FILES=()
SPENT="0"
MAX_CELL="0"
HELPER="$ROOT/scripts/bench_llm_gateway_helper.py"

run_one() {
  local model="$1"
  local cascade="$2"
  local gap="${3:-0}"
  local gap_tag=""
  if [[ "$gap" == "1" ]]; then
    gap_tag="-gap"
  fi
  local tag="model-$(echo "$model" | tr '/' '_')-cascade-${cascade}${gap_tag}"
  local json_out="$OUT_DIR/insurance-$TS-$tag.json"
  local ing_out="$DB_DIR/ingest-$TS-$tag.json"
  local m1="$DB_DIR/m1-$tag.json" m2="$DB_DIR/m2-$tag.json"
  local cell_out="$OUT_DIR/insurance-$TS-$tag.cell.json"

  # Cumulative spend cap: skip a cell that could exceed the cap, assuming it costs as much as the priciest cell so far.
  if [[ -n "$SPEND_CAP_USD" ]] && python3 -c "import sys; sys.exit(0 if float('$SPENT') + float('$MAX_CELL') > float('$SPEND_CAP_USD') else 1)"; then
    echo "SPEND CAP: spent=$SPENT + max_cell=$MAX_CELL > cap=$SPEND_CAP_USD; skipping $model cascade=$cascade gap=$gap" >&2
    return 0
  fi

  echo "==> Matrix cell: model=$model cascade=$cascade gap_aliases=$gap"
  # Separate cache key when gap mining is on (DB contents differ).
  local cache="$INGEST_CACHE_DIR/$(echo "$model" | tr '/' '_')${gap_tag}"
  local reused=0
  local ing_metrics=""
  if [[ "${SKIP_INGEST:-0}" == "1" && -f "$cache/reasondb.redb" && -f "$cache/ingest.json" ]]; then
    echo "==> Reusing cached ingest for $model gap=$gap from $cache"
    cleanup || true
    rm -rf "$DB_DIR/data"
    mkdir -p "$DB_DIR/data"
    cp "$cache/reasondb.redb" "$DB_DIR/data/reasondb.redb"
    cp "$cache/ingest.json" "$ing_out"
    if [[ -f "$cache/ingest_metrics.json" ]]; then
      ing_metrics="$DB_DIR/mi-$tag.json"
      cp "$cache/ingest_metrics.json" "$ing_metrics"
    fi
    start_server "$model" "$cascade" "$gap" keep
    reused=1
  else
    start_server "$model" "$cascade" "$gap"
    python3 "$HELPER" ingest "$BASE_URL" "$TABLE" "$ROOT/tutorials/data/insurance" markdown_aware true >"$ing_out"
    if [[ "${SAVE_INGEST:-1}" == "1" ]]; then
      # Snapshot ingest-phase LLM usage first: restarting the server resets its /metrics counters.
      ing_metrics="$DB_DIR/mi-$tag.json"
      python3 "$HELPER" metrics "$BASE_URL" >"$ing_metrics"
      # Stop the server so the redb file is quiescent, snapshot it, then restart on the same DB.
      cleanup || true
      mkdir -p "$cache"
      cp "$DB_DIR/data/reasondb.redb" "$cache/reasondb.redb"
      cp "$ing_out" "$cache/ingest.json"
      cp "$ing_metrics" "$cache/ingest_metrics.json"
      start_server "$model" "$cascade" "$gap" keep
    fi
  fi
  local tid
  tid="$(python3 -c "import json;print(json.load(open('$ing_out'))['table_id'])")"
  python3 "$HELPER" metrics "$BASE_URL" >"$m1"

  local extra=()
  # REASON cases only by default, so metrics diffs reflect the matrix (set SKIP_XREF=0 to add the /v1/search xref suite).
  if [[ "${SKIP_XREF:-1}" == "1" ]]; then
    extra+=(--skip-xref)
  fi
  if [[ -n "$CASE_LIMIT" ]]; then
    extra+=(--case-limit "$CASE_LIMIT")
  fi
  if [[ "${LEGACY_ONLY:-0}" == "1" ]]; then
    extra+=(--legacy-only)
  fi
  if [[ "${JUDGE:-0}" == "1" ]]; then
    extra+=(--judge)
  fi
  extra+=(--eval-file "$ROOT/tutorials/data/insurance/eval/insurance_reason_eval.json")
  set +e
  ./target/release/reasondb-bench-insurance \
    --base-url "$BASE_URL" \
    --table "$TABLE" \
    --table-id "$tid" \
    --json-out "$json_out" \
    "${extra[@]}" \
    | tee "$OUT_DIR/insurance-$TS-$tag.txt"
  local rc=${PIPESTATUS[0]}
  set -e
  python3 "$HELPER" metrics "$BASE_URL" >"$m2"
  local cell_cost
  cell_cost="$(python3 "$HELPER" cell "$json_out" "$ing_out" "$m1" "$m2" "$model" "$cascade" "$cell_out" "$reused" "$ing_metrics" "$gap")"
  CELL_FILES+=("$cell_out")
  SPENT="$(python3 -c "print(float('$SPENT') + float('$cell_cost'))")"
  MAX_CELL="$(python3 -c "print(max(float('$MAX_CELL'), float('$cell_cost')))")"
  echo "==> cell cost (gateway list price) = $cell_cost USD; cumulative = $SPENT USD; bench exit = $rc"
}

# CELLS selects matrix cells (default: all four). PRIOR_CELLS is a space-separated list of
# *.cell.json files from an earlier run that are merged into the summary and counted toward the spend cap.
# Cell grammar: old|new : cascade(true|false) [:gap]
CELLS="${CELLS:-old:false new:false new:true old:true}"
for pc in ${PRIOR_CELLS:-}; do
  CELL_FILES+=("$pc")
  pc_cost="$(python3 -c "import json;print(json.load(open('$pc'))['total_cost_usd_gateway_list'])")"
  SPENT="$(python3 -c "print(float('$SPENT') + float('$pc_cost'))")"
  MAX_CELL="$(python3 -c "print(max(float('$MAX_CELL'), float('$pc_cost')))")"
done
for cell in $CELLS; do
  IFS=':' read -r which cascade gap_flag <<<"$cell"
  case "$which" in
    old) m="$MODEL_OLD" ;;
    new) m="$MODEL_NEW" ;;
    *) echo "bad cell $cell" >&2; exit 2 ;;
  esac
  gap=0
  if [[ "${gap_flag:-}" == "gap" ]]; then
    gap=1
  fi
  run_one "$m" "$cascade" "$gap"
done

python3 "$HELPER" summary "$SUMMARY" "$TS" "$CASE_LIMIT" "$SPEND_CAP_USD" "${CELL_FILES[@]}"
echo "==> Done. Summary: $SUMMARY (cumulative est. spend $SPENT USD)"
