#!/usr/bin/env bash
# Run every Rust gate that CI runs. Usage: tools/check.sh [--fix]
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "${1:-}" == "--fix" ]]; then
  cargo fmt --all
  cargo clippy --all-targets --all-features --fix --allow-dirty --allow-staged
fi

cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
