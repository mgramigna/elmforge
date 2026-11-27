---
name: cql-spec
description: Look up the CQL 2.0.0 specification (HL7 Clinical Quality Language) — operator semantics, ELM node definitions, type system, conversions, query/retrieve semantics, grammar, trial-use status, and the official conformance tests. Use whenever planning, implementing, reviewing, or answering questions about CQL/ELM behavior in this repo, before relying on memory of the spec.
---

# CQL spec reference

The spec lives in `spec/` as small, pre-split Markdown files (~100–2,500 tokens each), generated from the
official CQL 2.0.0 publication by `tools/spec/build.ts`. The whole spec is ~200k tokens — **never read a whole
chapter or a `.tsv` file in full.** Find the one or two sections you need, then read only those.

## Setup (first use)

`spec/` is **not committed** (the spec is © HL7, all rights reserved) — it is downloaded and generated locally.
`node tools/spec/lookup.ts …` builds it automatically if missing or stale. If you want to read/grep files
directly and `spec/INDEX.md` doesn't exist, run `node tools/spec/build.ts` first (needs network once, ~28 MB,
a few seconds). If it fails with a checksum mismatch, upstream changed — stop and tell the user; don't edit
the pins yourself. If there is no network, say so rather than answering from memory.

Never `git add` anything under `spec/` except `spec/README.md`, and never paste large spans of spec text into
committed files — cite paths/URLs and paraphrase or quote briefly.

## How to find things (cheapest first)

1. **Lookup CLI** — fuzzy match on operator / ELM node / section titles; prints paths + token sizes:
   ```sh
   node tools/spec/lookup.ts overlaps
   node tools/spec/lookup.ts "type inference"
   ```
2. **Conformance tests for an operator** — compact `expression => expected` list:
   ```sh
   node tools/spec/lookup.ts --tests Overlaps
   node tools/spec/lookup.ts --tests CqlListOperatorsTest#Equal   # disambiguate by file
   ```
3. **Grep the tables** (one line per row, never read them whole):
   - `rg -i '\bSlice\b' spec/v2.0.0/operators.tsv` — columns: `category elm_node since elm_section cql_reference tests`
   - `rg -i 'promotion' spec/v2.0.0/sections.tsv` — columns: `id level title breadcrumb file words status`
4. **Full-text search** when titles don't help: `rg -il 'null boundar' spec/v2.0.0/sections` then read the hits.
5. **Browse**: `spec/INDEX.md` (~2k tokens) has the table of contents and a "where to look" table. Folders
   with an `index.md` list their children with word counts.

## Compiler work

Start with lexical rules and grammar for parsing, function resolution and conversions for type checking,
and translation semantics plus the target schema for emission. For 1.5.3, use the matching grammar from the
[HL7 1.5.3 source tag](https://github.com/HL7/cql/tree/v1.5.3) and the pinned ELM XSDs in
`.cache/spec-src/elm-1.5.3/schema/`; the indexed grammar and XSDs below are for 2.0.

Check acceptance and rejection as well as emitted ELM. For translator differential tests, compare normalized ELM
with the same language version, model info, and translator options. Normalize only incidental differences;
keep overloads, conversions, and expression structure visible. Use official conformance cases to check observable
behavior separately from translator output shape.

## Which part of the spec answers what

| Need | Source |
| --- | --- |
| Runtime semantics of an operator (nulls, precision, examples) | `09-b-cqlreference/<category>/<op>.md` (Appendix B) |
| ELM node shape, operands, attributes | `04-logicalspecification/<category>/<Node>.md` + `spec/v2.0.0/elm/schema/expression.xsd` |
| Expected results | `--tests` above; files in `spec/tests/cql-tests/tests/cql/*.xml` |
| CQL → ELM mapping, translator options | `06-translationsemantics/`, `03-developersguide/` |
| Types, implicit conversion, promotion/demotion, overload resolution | `03-developersguide/types/`, `03-developersguide/libraries/function-resolution.md` |
| Query/retrieve/context evaluation | `05-languagesemantics/`, `04-logicalspecification/queries/`, `.../external-data/` |
| Date/time/duration edge cases | `15-h-timeintervalcalculations/`, `09-b-cqlreference/date-and-time-operators/` |
| Lexer/parser | `spec/v2.0.0/grammar/cql.g4` (imports `fhirpath.g4`), `03-developersguide/lexical-elements/` |
| What's new/changed in 2.0 vs 1.5.3 | `spec/v2.0.0/r2-changes.md` |
| Real-world CQL + translator ELM output | `spec/v2.0.0/examples/*.cql` / `*.json` |

An operator usually needs **both** its Appendix B entry (semantics) and its Chapter 4 entry (ELM). Every section
file's frontmatter has `related:` links to its counterpart and its test groups — follow those instead of searching.

## Versions and trial-use

- The project targets the **1.5.3 normative core first**, then 2.0 trial-use features behind a language-version
  flag. 2.0 has no breaking changes vs 1.5.3; its clarifications to 1.5 operators apply to both versions.
- Frontmatter `status: trial-use (2.0)` means the section contains content marked as introduced in 2.0 (read the
  marker in the text — it may cover only part of the section). `trial-use (1.5)` content was already trial-use in 1.5.3.
- `since 2.0` in `operators.tsv` means the ELM type is absent from the 1.5.3 schema.

## When things disagree

Spec text vs conformance tests vs the reference implementations can disagree. Note it explicitly in your output
(cite both), prefer the spec text + the 2.0 clarification, and flag it for the user rather than silently choosing.

## Citing

Cite sections by repo path plus canonical URL from frontmatter, e.g.
`spec/v2.0.0/sections/09-b-cqlreference/interval-operators/overlaps.md` (https://cql.hl7.org/09-b-cqlreference.html#overlaps).
In code comments use the short form `// spec: 09-b-cqlreference#overlaps`.

## Broad research

For questions that span many sections (e.g. "how do nulls flow through all interval operators?"), delegate to a
research subagent with instructions to use this skill and return a summary with citations — keep raw spec text out
of the main context.

## Regenerating

`node tools/spec/build.ts --fetch` re-downloads the pinned sources (`tools/spec/sources.json`) into
`.cache/spec-src/` and rebuilds `spec/`. Never edit generated files under `spec/` by hand.
