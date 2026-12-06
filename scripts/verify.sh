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

echo "[1/5] cargo fmt --all -- --check"
cargo fmt --all -- --check

echo "[2/5] cargo clippy --workspace --all-targets -- -D warnings"
cargo clippy --workspace --all-targets -- -D warnings

echo "[3/5] cargo test -p domain"
cargo test -p domain

echo "[4/5] cargo test -p sim"
cargo test -p sim

echo "[5/5] cargo check -p app"
cargo check -p app

echo "All 5 verification checks passed."
