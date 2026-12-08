# Elmforge

A native Rust compiler for HL7 Clinical Quality Language (CQL), targeting ELM JSON.

Elmforge compiles CQL 1.5.3 Libraries that use only the System model: every 1.5 Conformance Suite test compiles to ELM the Reference Translator agrees with, or to ELM that a recorded Deviation explains. It also loads Model Infos and compiles property access, FHIRPath methods, instance selectors, FHIRHelpers conversions, and `Retrieve` on their types. Every FHIR 4.0.1 Library in the Measure Corpus compiles the same way.

The CLI bundles the FHIR 4.0.1 Model Info and FHIRHelpers 4.0.1. Files in `--model-path` and `--lib-path` directories always win over them.

## Why Elmforge

The [Reference Translator](https://github.com/cqframework/clinical_quality_language) from cqframework is the standard CQL-to-ELM compiler. It runs on the JVM and, through Kotlin Multiplatform, on JavaScript. Elmforge is an independent compiler for CQL 1.5.3 that emits the same ELM. Its ELM is shaped the way the translator's is, so engines built to read the translator's output can read Elmforge's.

It differs from the translator in five ways:

- **The spec decides what compiles.** Where the translator departs from the CQL 1.5.3 spec, Elmforge follows the spec. [`tests/deviations.toml`](tests/deviations.toml) records 75 such places, each with the spec text that decides it: 28 where the translator accepts invalid CQL, 24 where it rejects valid CQL, 17 where it emits ELM with the wrong meaning, and 6 where the spec is silent and Elmforge records its choice. A test for each entry fails if the translator is fixed, so the list stays current. Some of the ELM differences change results:
  - A retrieve whose value set comes from a parameter or another expression gets a code comparator but no codes from the translator, so the terminology filter is lost.
  - When two choice types share one alternative, the translator casts both operands to it, so comparing a String with a DateTime gives null instead of false.
  - The translator infers a generic operator's type from its first typed operand, so `null in {1}` and `1 in {null}` resolve to different overloads. Elmforge's overload resolution doesn't depend on operand order or definition order ([ADR 0008](docs/adr/0008-overload-resolution-without-order-dependence.md)).
- **A Library with errors produces no ELM.** When the translator hits an error, it still writes ELM, with `Null` in place of each failing expression and the errors stored as annotations. That ELM runs, but its clinical logic is wrong unless the consumer checks the annotations first. Elmforge returns diagnostics separately and writes no ELM when there's an error. Warnings don't block output ([ADR 0007](docs/adr/0007-diagnostics-outside-elm-no-elm-on-error.md)).
- **Diagnostics are written for people and for tools.** Each diagnostic has a stable code, a source span, and notes, and is printed with the offending source shown. One mistake produces one error, not a cascade. `--diagnostics json` prints the same information for editors and CI.
- **It's one native binary.** There's no JVM or Node to install: the `elmforge` binary includes FHIR 4.0.1 and FHIRHelpers, so `elmforge compile` needs no setup. The compiler core does no file or network I/O and builds for `wasm32-unknown-unknown`. A host passes source text in through a Resolver, so the same core can run in a browser, a server, or an editor ([ADR 0003](docs/adr/0003-host-resolver-boundary.md)).
- **It's fast.** See [Performance](#performance).

The translator is still the better choice in some cases. It is the reference implementation and the most widely deployed. It also emits ELM XML, offers options Elmforge doesn't, such as compatibility levels, and has been used with many more models than Elmforge has been tested against. Elmforge's narrative chunks and `localId`s also differ from the translator's by design, so tools that depend on the translator's exact `localId`s need changes.

## Performance

Measured on an Apple M3 Max against every other CQL-to-ELM translator. Each time is a median, and each cell shows how many times longer the other translator takes than Elmforge:

| Workload | Elmforge | Reference Translator (JS) | Reference Translator (JVM) | Firely (.NET) | fhir-fli (Dart) |
| --- | --- | --- | --- | --- | --- |
| Measure, in-process | 16 ms | 511 ms (32×) | 130 ms (8×) | 425 ms¹ | 59 ms (4×) |
| Measure, CLI cold start | 19 ms | 978 ms (51×) | 783 ms (41×) | 1,254 ms¹ | 140 ms (7×) |
| Conformance Suite (2,043 Libraries), in-process | 37 ms | 6,373 ms (172×) | 4,613 ms (124×) | 9,175 ms (248×) | 314 ms (8×) |
| Conformance Suite, one cold start | 306 ms | 7,037 ms (23×) | 5,549 ms (18×) | 12,730 ms (42×) | 563 ms (2×) |

A measure is one of the 16 in the Measure Corpus, compiled with its includes and the FHIR 4.0.1 Model Info; the times are means over the measures. The fhir-fli translator does less work than the others: it doesn't resolve or type-check included Libraries, and its FHIR model is compiled in. ¹Firely reports errors on 11 of the 16 measures, so its mean covers only the other 5.

[`tools/bench/`](tools/bench/README.md) runs these benchmarks; [the full results](tools/bench/results/apple-m3-max.md) include per-measure times and Model Info loads.

## Status

Elmforge is in beta. Version 0.x makes no compatibility promises: the library API, the CLI flags, and the ELM it emits may change between releases.

- **CQL version:** Elmforge targets CQL 1.5.3. `--language-version 2.0` turns on the 2.0 features Elmforge supports so far, and that support is incomplete.
- **Models:** Elmforge is tested against the System model and FHIR 4.0.1. Other Model Infos (QI-Core, for example) load through `--model-path`, but no corpus covers them yet.
- **Differences from the Reference Translator:** Where Elmforge's ELM intentionally differs from the translator's, the difference is recorded in [`tests/deviations.toml`](tests/deviations.toml). Check it before you report a difference as a bug.

If a Library fails to compile, compiles to ELM that differs from the translator's in a way no Deviation explains, or crashes the compiler, please [open an issue](https://github.com/mgramigna/elmforge/issues) with the CQL attached.

## Install

On macOS or Linux, install a prebuilt binary:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/mgramigna/elmforge/releases/latest/download/elmforge-cli-installer.sh | sh
```

On Windows, in PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/mgramigna/elmforge/releases/latest/download/elmforge-cli-installer.ps1 | iex"
```

Each [GitHub Release](https://github.com/mgramigna/elmforge/releases) also has the archives for each platform. With Rust 1.96 or later, you can build it from crates.io instead:

```sh
cargo install --locked elmforge-cli
```

Each method installs the `elmforge` binary. To compile a measure and the Libraries it includes:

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
tools/bench/run.sh      # the performance baseline: Elmforge and the other translators on this machine
```

Rust builds need only Cargo and the Rust toolchain. Spec lookup, the end-to-end run, and the baseline require Node.js 24 or later and, on a fresh machine, access to the pinned upstream sources. See [spec/README.md](spec/README.md) for details.

## License

Elmforge is licensed under the [MIT License](LICENSE). Files it bundles or derives from third-party sources keep their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
