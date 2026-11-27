# spec/

A local, agent-navigable copy of the [CQL specification](https://cql.hl7.org/) (v2.0.0, R2 STU1) and the
official conformance tests, **generated on demand** by `tools/spec/build.ts`.

Only this README is committed. The CQL specification is © HL7 International, all rights reserved — its text,
grammars, schemas and examples must not be redistributed, so each developer/agent downloads it directly from
HL7. Everything else in this directory is gitignored.

## Getting it

```sh
node tools/spec/lookup.ts <anything>   # builds automatically on first use / when stale
node tools/spec/build.ts               # or build explicitly (add --fetch to force re-download)
```

Requires Node ≥ 24, `curl`, `unzip`, `git`, and network access once (~28 MB from cql.hl7.org + GitHub).
Downloads go to `.cache/spec-src/` and are verified against the sha256 / commit pins in
`tools/spec/sources.json`, so every machine generates identical files and paths cited in code stay valid.
If upstream changes, the build fails with a checksum error instead of silently producing different output.

Agents: use the `cql-spec` skill (`.agents/skills/cql-spec/SKILL.md`, symlinked at `.claude/skills`).

## Layout (after building)

| Path | What |
| --- | --- |
| `INDEX.md` | Table of contents + "where to look" guide |
| `v2.0.0/sections/` | Spec chapters split at headings into ≤ ~2.5k-token files, with frontmatter (canonical URL, status, related links). Cross-references rewritten to point at local files. |
| `v2.0.0/operators.tsv` | ELM node ↔ ELM section (Ch 4) ↔ CQL reference section(s) (App B) ↔ conformance test groups |
| `v2.0.0/sections.tsv` | Every heading → file, word count, trial-use status |
| `v2.0.0/r2-changes.md` | 1.5.3 → 2.0 delta: ELM schema diff + sections the spec marks trial-use |
| `v2.0.0/grammar/` | ANTLR4 grammars (`cql.g4`, `fhirpath.g4`) |
| `v2.0.0/elm/schema/` | ELM XSDs |
| `v2.0.0/examples/` | Example CQL libraries with translator-produced ELM JSON |
| `tests/cql-tests/` | [cqframework/cql-tests](https://github.com/cqframework/cql-tests) (Apache 2.0) at the pinned commit |
| `.stamp` | Hash of `sources.json` + `build.ts`; `lookup.ts` rebuilds when it doesn't match |

## Sources (pinned in `tools/spec/sources.json`)

- CQL 2.0.0 full IG: `https://cql.hl7.org/R2/full-ig.zip` — the version-specific URL, not `/full-ig.zip`, which
  always serves the latest publication. Ships Markdown alongside HTML; HTML is used only for anchor ids.
- CQL 1.5.3 ELM schemas: `HL7/cql` tag `v1.5.3`, `input/images/elm/schema/` (for the ELM diff; the
  `cql.hl7.org/N1A/elm-schemas.zip` archive is stale and predates 1.5).
- Conformance tests: `cqframework/cql-tests` at a pinned commit.

To bump a source: edit `sources.json` (URL/commit and sha256), run `node tools/spec/build.ts --verbose`, and
review the report (unmatched operators/tests, unresolved links). Name mismatches between Appendix B, Chapter 4
and the tests (e.g. `Properly Includes` ↔ `ProperIncludes`, `Skip`/`Take`/`Tail` ↔ `Slice`) are handled by the
`REF_TO_ELM` / `TEST_TO_ELM` tables in `build.ts`.
