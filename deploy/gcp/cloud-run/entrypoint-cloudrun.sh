#!/usr/bin/env bash
set -Eeo pipefail

# Cloud Run injects PORT; map it onto ReasonDB's listen port.
export REASONDB_HOST="${REASONDB_HOST:-0.0.0.0}"
export REASONDB_PORT="${PORT:-${REASONDB_PORT:-4444}}"
export REASONDB_PATH="${REASONDB_PATH:-/tmp/reasondb.redb}"

# Prefer an explicit writable path under /tmp on Cloud Run (ephemeral FS).
mkdir -p "$(dirname "$REASONDB_PATH")"

exec reasondb-server "$@"
