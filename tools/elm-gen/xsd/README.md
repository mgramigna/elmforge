# Vendored ELM schemas

Unmodified copies of the Reference Translator's ELM XSDs, the input to `tools/elm-gen/generate.ts` (ADR 0005).

- Source: [cqframework/clinical_quality_language](https://github.com/cqframework/clinical_quality_language)
  v5.7.0, commit `6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8` (the `cql-translator` pin in `references.toml`),
  directory `schemas/elm/`.
- License: Apache License 2.0, in `LICENSE` here. See also `THIRD_PARTY_NOTICES.md`.
- `types.xsd` (the separate System type namespace) is not vendored: `library.xsd` never includes it.

When the translator pin moves, replace these files from the new commit, rerun the generator, and update this file.
