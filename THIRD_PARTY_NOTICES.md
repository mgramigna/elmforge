# Third-party notices

## Agent skills

The source revisions for the Matt Pocock skills are recorded in `skills-lock.json`.

## CQL specification and conformance tests

The CQL specification is © HL7 International, all rights reserved, and is not redistributed here.
`tools/spec/build.ts` downloads it locally into the gitignored `spec/` directory. The cqframework/cql-tests
conformance suite (Apache 2.0) is downloaded the same way.

`tests/corpus/conformance/` is derived from cqframework/cql-tests (https://github.com/cqframework/cql-tests) at
commit `0a8f7d32809cd1b8f595b89e415bcfc855913b28`, licensed under the Apache License 2.0. Each case's `.cql` file
wraps one test's expression in a Library, and its `case.toml` records the test's name, group, version tags, and
`invalid` attribute. `tools/conformance/generate.ts` writes them; the `.status.json` and `.elm.json` beside them are
the Reference Translator's output for those Libraries.

## ELM schemas from the Reference Translator

`tools/elm-gen/xsd/` vendors four ELM XSDs (`expression.xsd`, `clinicalexpression.xsd`, `library.xsd`,
`cqlannotations.xsd`) unmodified from cqframework/clinical_quality_language v5.7.0 (commit
`6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8`, `schemas/elm/`), licensed under the Apache License 2.0; a copy of the
license is in `tools/elm-gen/xsd/LICENSE`. The generated `crates/elmforge-elm/src/generated.rs` is derived from them
and includes their documentation text.
