# Elmforge

A native Rust compiler for HL7 Clinical Quality Language (CQL), targeting ELM JSON. Elmforge is a companion to [Efficacy](https://github.com/mgramigna/efficacy), which executes ELM.

Elmforge compiles CQL 1.5.3 Libraries that use only the System model: every 1.5 Conformance Suite test compiles to ELM the Reference Translator agrees with, or to ELM that a recorded Deviation explains. It also loads Model Infos and compiles property access, FHIRPath methods, instance selectors, FHIRHelpers conversions, and `Retrieve` on their types. Every FHIR 4.0.1 Library in the Measure Corpus compiles the same way.

On an Apple M3 Max, Elmforge compiles a Measure Corpus measure with its includes and the FHIR Model Info in about 15 ms in-process, ~35× faster than the Reference Translator's 546 ms, and in about 19 ms as a CLI cold start, ~50× faster than its 954 ms.

The CLI bundles the FHIR 4.0.1 Model Info and FHIRHelpers 4.0.1. Files in `--model-path` and `--lib-path` directories always win over them.

## Status

Elmforge is in beta. Version 0.x makes no compatibility promises: the library API, the CLI flags, and the ELM it emits may change between releases.

- **CQL version:** Elmforge targets CQL 1.5.3. `--language-version 2.0` turns on the 2.0 features Elmforge supports so far, and that support is incomplete.
- **Models:** Elmforge is tested against the System model and FHIR 4.0.1. Other Model Infos (QI-Core, for example) load through `--model-path`, but no corpus covers them yet.
- **Differences from the Reference Translator:** Where Elmforge's ELM intentionally differs from the translator's, the difference is recorded in [`tests/deviations.toml`](tests/deviations.toml). Check it before you report a difference as a bug.

If a Library fails to compile, compiles to ELM that differs from the translator's in a way no Deviation explains, or crashes the compiler, please [open an issue](https://github.com/mgramigna/elmforge/issues) with the CQL attached.

## Install

Installing needs Rust 1.96 or later:

```sh
cargo install --locked --git https://github.com/mgramigna/elmforge elmforge-cli
```

This installs the `elmforge` binary. To compile a measure and the Libraries it includes:

```sh
elmforge compile --lib-path cql/ --out-dir elm/ cql/MyMeasure.cql
```

Elmforge writes `<Name>-<version>.json` for each Library into `--out-dir`. Diagnostics go to stderr. `--diagnostics json` prints them as one JSON document on stdout instead. Run `elmforge compile --help` to list every option.

## Source narrative

By default, every declaration with source text (the `library` header, `using`, `include`, and each `codesystem`, `valueset`, `code`, `concept`, `parameter`, `context`, `define`, and `function`) has one `Annotation` that carries its source narrative (`Annotation.s`). Tools that highlight measure logic can use it. The narrative runs from the declaration's header comment to its last token. Each ELM node with a source span gets one chunk whose `r` is the node's `localId`, nested by span, so joining the chunks' text reproduces the source exactly. The chunks follow Elmforge's own syntax tree, so their boundaries and `localId`s differ from the Reference Translator's by design ([ADR 0004](docs/adr/0004-one-semantic-profile-superset-metadata.md)).

To turn it off, pass `--no-narrative` to `elmforge compile`, or set `Options::narrative` to `false` in the library. With `--no-local-ids`, the narrative keeps its text but drops every `r`. On the Measure Corpus, narrative makes the ELM JSON about 11% larger. A measure compiled in-process from scratch, with its includes and the FHIR Model Info, takes about 1% longer.

## Layout

- `crates/elmforge`: the pure compiler core. No filesystem or network access; builds for `wasm32-unknown-unknown`.
- `crates/elmforge-elm`: the ELM wire types. Usable on their own; also builds for `wasm32-unknown-unknown`.
- `crates/elmforge-cli`: the `elmforge` command-line tool.
- `crates/elmforge-harness`: the dev-only verification harness (`publish = false`).

## Development

```sh
tools/check.sh   # every CI gate, including the wasm32 build
node tools/spec/lookup.ts "function resolution"
node tools/e2e/run.ts   # run Elmforge's ELM on the translator's engine (ADR 0006)
tools/bench/run.sh      # the performance baseline: Elmforge and the translator on this machine
```

Rust builds need only Cargo and the Rust toolchain. Spec lookup, the end-to-end run, and the baseline require Node.js 24 or later and, on a fresh machine, access to the pinned upstream sources. See [spec/README.md](spec/README.md) for details.

## License

Elmforge is licensed under the [MIT License](LICENSE). Files it bundles or derives from third-party sources keep their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
