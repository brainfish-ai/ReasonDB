#!/usr/bin/env bash
set -Eeo pipefail

if [ "$(id -u)" = '0' ]; then
    mkdir -p /data
    # Network volumes (e.g. Azure Files) may not support chown — ignore failures.
    chown -R reasondb:reasondb /data 2>/dev/null || true
    if su-exec reasondb test -w /data 2>/dev/null; then
        exec su-exec reasondb "$BASH_SOURCE" "$@"
    fi
    echo >&2 "reasondb: /data not writable by reasondb user — continuing as root (cloud volume)"
fi

# If the first argument looks like a flag, prepend the server binary.
if [ "${1:0:1}" = '-' ]; then
    set -- reasondb-server "$@"
fi

# If the command is reasondb-server, validate the data directory is writable.
if [ "$1" = 'reasondb-server' ]; then
    if [ ! -w /data ]; then
        echo >&2 "reasondb: /data is not writable — check volume permissions"
        exit 1
    fi
fi

# Cluster Console: ensure it binds on all interfaces inside containers unless overridden.
if [ "$1" = 'reasondb-webui' ]; then
    export REASONDB_UI_HOST="${REASONDB_UI_HOST:-0.0.0.0}"
    export REASONDB_URL="${REASONDB_URL:-http://127.0.0.1:4444}"
fi

exec "$@"
