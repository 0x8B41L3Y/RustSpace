#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [[ "${CONTAINER_ID:-}" != "rust-dev" ]]; then
  if command -v distrobox >/dev/null 2>&1; then
    exec distrobox enter rust-dev -- bash -lc "cd \"${ROOT_DIR}\" && ./scripts/verify.sh"
  else
    echo "ERROR: Not inside rust-dev container and distrobox is not available." >&2
    exit 1
  fi
fi

cd "${ROOT_DIR}"

echo "[1/6] python3 scripts/check_guardrails.py"
python3 scripts/check_guardrails.py

echo "[2/6] cargo fmt --all -- --check"
cargo fmt --all -- --check

echo "[3/6] cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

echo "[4/6] cargo test -p domain"
cargo test -p domain

echo "[5/6] cargo test -p sim"
cargo test -p sim

echo "[6/6] cargo test -p app"
cargo test -p app

echo "All 6 verification checks passed."
