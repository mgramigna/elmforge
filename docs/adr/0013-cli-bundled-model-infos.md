# The CLI bundles FHIR 4.0.1 as a fallback Resolver

[ADR 0003](0003-host-resolver-boundary.md) keeps every Model Info but System out of the core and lets a CLI ship a convenience set as its own Resolver. Almost every real Library needs FHIR and FHIRHelpers, so `elmforge-cli` embeds the FHIR 4.0.1 Model Info and FHIRHelpers 4.0.1, and `elmforge compile` works with no setup. The core is unchanged, still resolves both through the Resolver, and grows neither its native nor its `wasm32` build.

## Rules

- **Precedence.** `--model-path` and `--lib-path` always win, and the bundle is only a fallback. A path file that matches by name but declares the wrong version is an error and does not fall through to the bundle. There is no opt-out flag.
- **Versions.** The bundle answers a request for exactly `4.0.1`, or one with no version. FHIRHelpers `4.0.001`, which published measures include, is a different string and comes from their own directory. The translator's default of FHIR 3.0.0 is its host policy, not ours.
- **Identity.** Diagnostics name a bundled source `<bundled>/<file>`, for example `<bundled>/FHIR-4.0.1.xml`.
- **Provenance.** `crates/elmforge-cli/bundled/` holds byte-identical copies from the pinned translator commit (Apache-2.0), with recorded SHA-256s, a `THIRD_PARTY_NOTICES.md` entry, and a script under `tools/` that refetches and checks them. The harness and the Oracle tool read these same copies, so both compilers always load one file.
- **Storage.** Embedded raw with `include_str!`, adding about 3.5 MB to the binary. Compress only if measured size or cold-start numbers justify it.

## Considered Options

- **Requiring `--model-path`:** every first use would start with finding a file that is published only inside a jar or an IG package.
- **An optional core feature:** this would tie core releases to IG releases, which ADR 0003 rejects.
- **The IG package's FHIR 4.0.1 file:** it is smaller (761 KB), but it spells choices differently and has one more retrievable type than the file the translator loads.
- **A precompiled Model Info:** the XML is parsed once per `Cache`. Model load is its own benchmark line, and a second format waits until that number asks for it.

## Consequences

- QI-Core and US Core join the same table in later milestones.
- The decisions are recorded on [Bundling Model Infos in the CLI](https://github.com/mgramigna/elmforge/issues/87).
