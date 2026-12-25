#!/usr/bin/env bash
# Runs the checks that CI runs. Stops at the first one that fails.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/../.."

echo "== Formatting"
if ! cargo fmt --all -- --check; then
    echo 'Run "cargo fmt --all" to fix this.' >&2
    exit 1
fi
echo "== Clippy"
cargo clippy --workspace --all-targets --locked -- -D warnings
echo "== Tests"
cargo test --workspace --locked
echo "== Dependencies"
if command -v cargo-deny >/dev/null; then
    cargo deny check
else
    echo 'Skipped: cargo-deny is not installed. Get it with "cargo install --locked cargo-deny".'
fi
echo
echo "All checks that ran passed."
