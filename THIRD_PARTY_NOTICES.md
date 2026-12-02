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

## Sources bundled in the CLI

`crates/elmforge-cli/bundled/` holds unmodified copies of two files from cqframework/clinical_quality_language v5.7.0
(commit `6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8`, `quick/src/main/resources/org/hl7/fhir/`), licensed under the
Apache License 2.0; a copy of the license is in `crates/elmforge-cli/bundled/LICENSE`. The `elmforge` binary embeds
both. `tools/bundle/fetch.ts` refetches them and checks their SHA-256s:

- `FHIR-4.0.1.xml`, upstream `fhir-modelinfo-4.0.1.xml`:
  `16fa8119e074ebfb6a301b58af72417c2360dca899e89f6e3bd1d9a0e4789722`
- `FHIRHelpers-4.0.1.cql`: `6748661c16fe66dd07a68f07f77f7fea44e8b933d265dcc3c575964ba8329591`

## Measure Corpus

The `.cql` files in `tests/corpus/measures/` are 27 unmodified Libraries from `input/cql` of
cqframework/ecqm-content-r4-2021 (https://github.com/cqframework/ecqm-content-r4-2021) at commit
`8790bae5baa29954f52558c0519f0bdb0e46c0f2`, dedicated to the public domain under CC0 1.0 (`LICENSE` in that
directory). The repository's 11 NCQA Libraries are not included. The `.status.json` and `.elm.json` files are the
Reference Translator's output for those Libraries.

## UCUM

The Unified Code for Units of Measure (UCUM) is copyright © 1999-2024 Regenstrief Institute, Inc., all rights
reserved, and is used under the UCUM Copyright Notice and License, version 1.1
(https://github.com/ucum-org/ucum/blob/ef214f6da4e060690f1dca21873d535c35cd9793/LICENSE.md).
`crates/elmforge/src/unit/generated.rs` is a table of UCUM's prefix and unit codes, with each unit's metric,
special, and arbitrary flags. `tools/ucum-gen/generate.ts` writes it from `ucum-essence.xml`, UCUM version 2.2
(revision date 2024-06-17, ucum-org/ucum commit `ef214f6da4e060690f1dca21873d535c35cd9793`). The tool downloads the
file into the gitignored `.cache/ucum/`, and it is not redistributed here. Elmforge uses the table only to check that
units are valid UCUM (ADR 0011).

The UCUM functional tests (`UcumFunctionalTests.xml`, copyright © 2008-2009 Grahame Grieve and contributors, under
the Eclipse Public License 1.0) are downloaded the same way, from FHIR/Ucum-java commit
`151d11b34bba82ab4071f4c32c64494caf853d8c`, and only read by tests.
