# Elmforge

A native Rust compiler for HL7 Clinical Quality Language (CQL), targeting ELM JSON. Elmforge is a companion to [Efficacy](https://github.com/mgramigna/efficacy), which executes ELM.

This repository is a scaffold; compilation is not implemented yet. The first target is the CQL 1.5.3 normative core.

## Layout

- `crates/elmforge`: the pure compiler core. No filesystem or network access; builds for `wasm32-unknown-unknown`.
- `crates/elmforge-elm`: the ELM wire types. Usable on their own; also builds for `wasm32-unknown-unknown`.
- `crates/elmforge-cli`: the `elmforge` command-line tool.
- `crates/elmforge-harness`: the dev-only verification harness (`publish = false`).

## Getting started

```sh
tools/check.sh   # every CI gate, including the wasm32 build
node tools/spec/lookup.ts "function resolution"
node tools/e2e/run.ts   # run Elmforge's ELM on the translator's engine (ADR 0006)
```

Rust builds need only Cargo and the Rust toolchain. Spec lookup and the end-to-end run require Node.js 24 or later and, on a fresh machine, access to the pinned upstream sources. See [spec/README.md](spec/README.md) for details.
