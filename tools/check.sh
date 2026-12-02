#!/usr/bin/env bash
# Run every gate that the CI check job runs. Usage: tools/check.sh [--fix]
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ "${1:-}" == "--fix" ]]; then
  cargo fmt --all
  node tools/elm-gen/generate.ts
  node tools/catalog-gen/generate.ts
  node tools/ucum-gen/generate.ts
  cargo clippy --workspace --all-targets --all-features --fix --allow-dirty --allow-staged
fi

cargo fmt --all -- --check
# The ELM wire types are generated and checked in; regenerating must not change them.
node tools/elm-gen/generate.ts --check
# So is the System Catalog (ADR 0008).
node tools/catalog-gen/generate.ts --check
# So are the UCUM tables (ADR 0011); this also fetches the UCUM functional tests the core runs.
node tools/ucum-gen/generate.ts --check
# The sources the CLI bundles are byte-identical to the pinned upstream ones (ADR 0013).
node tools/bundle/fetch.ts --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --all-features
# The core and the ELM types must stay pure enough to build for wasm32.
RUSTFLAGS="${RUSTFLAGS:-} -D warnings" cargo build --target wasm32-unknown-unknown -p elmforge -p elmforge-elm
