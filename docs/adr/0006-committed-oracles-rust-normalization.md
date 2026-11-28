# Committed Oracles, normalization in Rust, and a strict ratchet

Differential Tests need the Reference Translator's output, but `cargo test` must need only Cargo, and the translator runs only in Node. So the corpus and its **Oracles** are committed to the repo: near-raw translator output, made deterministic but not normalized, plus a sidecar file with the translator's status (accepted, rejected, or crashed) and its full `translator.exceptions` list. All normalization happens in Rust at compare time, applied to both sides, so there is one implementation and a rule change never needs Node. A pinned Node tool regenerates every Oracle, and a required CI job on every PR fails on any diff. This costs several megabytes of committed JSON. We accepted that over caching, which would make `cargo test` depend on a network fetch or on Node.

## Rules

- **One Library per Conformance Suite test.** Per-file wrapping changes neighbouring tests' ELM. A test translated on its own is exactly the canonical ELM that [ADR 0001](0001-divergence-from-reference-translator.md)'s isolation rule requires, so order-dependent defines need no special handling.
- **The translator pin moves only by a reviewed change.** Oracles stay on v5.7.0, the version Efficacy consumes. A bump regenerates every Oracle and updates the Deviation registry in the same change. Nothing tracks `latest`.
- **Three-way agreement on acceptance.** For Conformance Suite cases, the suite's `invalid` attribute, the translator's status, and Elmforge's status must all agree unless the case cites a Deviation. Any disagreement that isn't recorded is a failure.
- **Deviations are checked in both directions.** A case that cites a registry entry asserts that Elmforge produces the entry's expected result, and that the committed Oracle, after normalization, still differs from it. Because of the second check, an upstream fix fails the next pin bump. Expected ELM is a full file written by hand and reviewed. It is never generated automatically.
- **Strict ratchet.** A committed expectations file marks every case as passing or failing. Both regressions and unexpected passes fail CI, so progress shows up in diffs instead of in growing skip lists.
- **End-to-end bar is relative.** Elmforge's ELM, run on the translator's own engine, must pass every Conformance Suite test that the translator's ELM passes on that engine. Tests that fail with the translator's ELM are engine gaps, not Elmforge's.

## Consequences

- Writing or editing a case needs Node 24. Running the tests doesn't.
- An Oracle file is evidence, not a spec. If a normalization rule changes, only the Rust comparator changes; the Oracles stay as they are.
- The decisions and their details are recorded on [Differential Test and Conformance Suite harness](https://github.com/mgramigna/elmforge/issues/17).
