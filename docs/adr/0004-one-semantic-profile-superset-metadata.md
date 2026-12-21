# One fixed semantic profile; debug metadata is a superset of the Reference Translator's

The Reference Translator's options mix two kinds of switch. Some change what CQL is accepted and what the ELM means (list and interval promotion/demotion, list traversal, method invocation, `RequireFromKeyword`, `compatibilityLevel`, date-range optimization). Others only add information (`localId`, `locator`, result types, signatures, source narrative). Elmforge has exactly one semantic profile: the `defaultOptions()` semantics of v5.7.0, which existing engines already consume. It emits the informational fields as a **superset** of the translator's, placed by Elmforge's own syntax tree rather than ANTLR's parse-tree boundaries. Each one is on by default and can be dropped at output time. Matching the translator's coverage node for node would bind the front end and type checker to ANTLR's tree shape for no semantic gain. Engines lose nothing from extra correct metadata.

## Rules

- **Semantics:** list promotion/demotion off, interval promotion/demotion off, list traversal on, method invocation on, `from` optional, compatibility level 1.5, no date-range optimization. There are no user switches for these. A FHIRPath-style list-promotion option may be added later as a new decision.
- **Result types:** on every expression node Elmforge builds, including inserted conversions.
- **Locators:** on every node built from source, in the translator's `L:C-L:C` convention.
- **`localId`:** unique on every node, numbered by Elmforge.
- **Signatures:** on every resolved invocation (`SignatureLevel.All`). The translator's `Overloads` level depends on definition order, which [ADR 0001](0001-divergence-from-reference-translator.md) forbids.
- **Source narrative (`Annotation.s`):** chunks are placed by Elmforge's own source spans, and matching the translator's chunk boundaries is a non-goal. Annotation tags (`Annotation.t`) are behaviour, not narrative. The rules, settled on [Narrative emission](https://github.com/mgramigna/elmforge/issues/107):
  - **Carriers.** The library header, `using`, `include`, `codesystem`, `valueset`, `code`, `concept`, `parameter`, `context`, and every `define` and function, as in the translator, and every CQL 2.0 `define type` and `define context`. Declarations with no source text (the implicit System `using`, the synthesized FHIRHelpers `include`, implicit contexts) carry none.
  - **Extent.** A declaration's narrative runs from its header comment, decided by the same rule as its tags, to its last token. Comments inside it are plain text.
  - **Chunks.** Lowering records the source span of every `localId` it assigns, and narrative nests those spans over the source text. Every ELM node with a source span gets exactly one chunk whose `r` is its `localId`. Nodes sharing a span nest outermost first, with the text in the innermost. Text between child spans becomes plain `value` chunks, one string per continuous run.
  - **Shape.** One `Annotation` per declaration, first in `annotation`, holds both `t` and `s`. `s` is a single `Narrative` object.
  - **Contract.** The text joins back into the declaration's exact source. Every `r` names a `localId` in the same Library. Every ELM node with a source span appears exactly once. Chunks nest by source containment, in source order, and are never empty. Not promised: the translator's chunk boundaries or `localId` numbering, or the translator-specific `localId` arithmetic and library-qualifier layout that fqm-execution relies on. Matching fqm-execution is a non-goal.
  - **No failure path.** If two spans partly overlap, the later chunk keeps its text and loses its `r`. Narrative never fails a compile; the harness's narrative checker enforces the contract on every compiled Library, so such a bug fails tests instead.
  - **Switches.** Unlike the other metadata, narrative is not built at all when it is off, since the option set is fixed per `Cache`. When `localId`s are off and narrative is on, the narrative keeps its text and drops every `r`.
- **No `CqlToElmInfo`:** Elmforge never claims a translator version or options it doesn't have. A harness that feeds Elmforge ELM to a translator-based engine injects it.

## Consequences

- Differential Tests run the translator at `defaultOptions()` plus `EnableResultTypes` with `signatureLevel=All`. They check that each translator result type matches Elmforge's. They tolerate Elmforge's extra result types, strip `localId`/narrative, and compare `locator` only on statements. Narrative is never Differential-Tested, because its boundaries and `localId`s differ by design; the narrative checker tests the contract instead.
- The front end must keep spans on every syntax node and the trivia between tokens, so narrative can be built without re-parsing. [ADR 0002](0002-hand-written-front-end-typed-ast.md) already provides both. Where its narrative chunks or locator coverage differ from ANTLR's boundaries, that is by design under this ADR, not a recorded Deviation: neither is part of the structural comparison.
- Elmforge's ELM JSON is larger than the translator's for the same Library. Consumers that need the smaller form drop fields at output time.
- The decisions are recorded on [Target translator options and normalization rules](https://github.com/mgramigna/elmforge/issues/12).
