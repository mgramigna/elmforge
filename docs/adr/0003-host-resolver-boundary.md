# The host supplies source text; the core parses it

The core must stay pure (no filesystem or network) and build for `wasm32`, but it still needs the Model Infos and included Libraries named by `using` and `include`. So the host implements a synchronous **Resolver** with two lookups: Model Info by name, optional namespace URL, and optional version, and Library by namespace URI, name, and optional version. Each lookup returns raw source text (Model Info XML or CQL) with a source identity for diagnostics, or "not found". The core parses that text itself. It embeds only the System Model Info, as XML parsed by the same code path, and bundles no other Model Info and no CQL Library, FHIRHelpers included.

## Rules

- **Versions:** a versioned request must equal the declared version exactly as a string. An unversioned request accepts whatever the Resolver returns. Default versions and "compatible version" fallback are Resolver policy, never core behaviour.
- **Included Libraries are CQL source only.** The core never accepts precompiled ELM.
- **Async hosts** use a core-provided dependency scan, which lists a Library's `using` and `include` lines, to prefetch the transitive set and then pass in an in-memory Resolver.

## Considered Options

- **Translator-style providers** with discovery, file-name conventions, and compatible-version search: these are filesystem policy and differ between the translator's JVM and JS builds.
- **A pure two-phase API** where the caller passes every source up front: simple hosts would have to compute the include graph themselves. The dependency scan gives async hosts this option without forcing it on everyone.
- **Precompiled ELM for included Libraries:** the translator accepts it only when the translator version and the full option set match exactly, and it needs result types on every definition. It is a cache, not a contract.
- **Bundling FHIR, QI-Core, US Core, QDM, or FHIRHelpers:** this would tie compiler releases to IG releases and grow the wasm binary.

## Consequences

- The case-by-case decisions (diamonds, cycles, namespaces, the cache, bad Model Info) are recorded on [Model Info ingestion and library resolution](https://github.com/mgramigna/elmforge/issues/15).
- A CLI that wants a convenience set of Model Infos ships it as its own Resolver, outside the core.
