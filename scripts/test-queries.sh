#!/usr/bin/env bash
# Thin wrapper — implementation is Rust (`reasondb-test-queries`).
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export RUSTC_WRAPPER="${RUSTC_WRAPPER:-}"
exec cargo run --manifest-path "$ROOT/Cargo.toml" -p reasondb-bench --bin reasondb-test-queries -- "$@"
