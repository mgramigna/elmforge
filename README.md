# Elmforge

A native Rust compiler for HL7 Clinical Quality Language (CQL), targeting ELM JSON. Elmforge is a companion to [Efficacy](https://github.com/mgramigna/efficacy), which executes ELM.

Elmforge compiles CQL 1.5.3 Libraries that use only the System model: every 1.5 Conformance Suite test compiles to ELM the Reference Translator agrees with, or to ELM that a recorded Deviation explains. It also loads Model Infos and compiles property access, FHIRPath methods, instance selectors, FHIRHelpers conversions, and `Retrieve` on their types. Every FHIR 4.0.1 Library in the Measure Corpus compiles the same way.

On an Apple M3 Max, Elmforge compiles a Measure Corpus measure with its includes and the FHIR Model Info in about 15 ms in-process, ~35× faster than the Reference Translator's 546 ms, and in about 19 ms as a CLI cold start, ~50× faster than its 954 ms.

The CLI bundles the FHIR 4.0.1 Model Info and FHIRHelpers 4.0.1. Files in `--model-path` and `--lib-path` directories always win over them.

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
tools/bench/run.sh      # the performance baseline: Elmforge and the translator on this machine
```

Rust builds need only Cargo and the Rust toolchain. Spec lookup, the end-to-end run, and the baseline require Node.js 24 or later and, on a fresh machine, access to the pinned upstream sources. See [spec/README.md](spec/README.md) for details.
