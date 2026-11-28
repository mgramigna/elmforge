# One fixed semantic profile; debug metadata is a superset of the Reference Translator's

The Reference Translator's options mix two kinds of switch. Some change what CQL is accepted and what the ELM means (list and interval promotion/demotion, list traversal, method invocation, `RequireFromKeyword`, `compatibilityLevel`, date-range optimization). Others only add information (`localId`, `locator`, result types, signatures, source narrative). Elmforge has exactly one semantic profile: the `defaultOptions()` semantics of v5.7.0, which Efficacy already consumes. It emits the informational fields as a **superset** of the translator's, placed by Elmforge's own syntax tree rather than ANTLR's parse-tree boundaries. Each one is on by default and can be dropped at output time. Matching the translator's coverage node for node would bind the front end and type checker to ANTLR's tree shape for no semantic gain. Engines lose nothing from extra correct metadata.

## Rules

- **Semantics:** list promotion/demotion off, interval promotion/demotion off, list traversal on, method invocation on, `from` optional, compatibility level 1.5, no date-range optimization. There are no user switches for these. A FHIRPath-style list-promotion option may be added later as a new decision.
- **Result types:** on every expression node Elmforge builds, including inserted conversions.
- **Locators:** on every node built from source, in the translator's `L:C-L:C` convention.
- **`localId`:** unique on every node, numbered by Elmforge.
- **Signatures:** on every resolved invocation (`SignatureLevel.All`). The translator's `Overloads` level depends on definition order, which [ADR 0001](0001-divergence-from-reference-translator.md) forbids.
- **Source narrative (`Annotation.s`):** chunks follow Elmforge's syntax tree; they must join back into the exact source text and every `r` must name a real `localId`. Matching the translator's chunk boundaries is a non-goal. Annotation tags (`Annotation.t`) are behaviour, not narrative.
- **No `CqlToElmInfo`:** Elmforge never claims a translator version or options it doesn't have. A harness that feeds Elmforge ELM to a translator-based engine injects it.

## Consequences

- Differential Tests run the translator at `defaultOptions()` plus `EnableResultTypes` with `signatureLevel=All`. They check that each translator result type matches Elmforge's. They tolerate Elmforge's extra result types, strip `localId`/narrative, and compare `locator` only on statements.
- The front end must keep spans on every syntax node and the trivia between tokens, so narrative can be built without re-parsing. [ADR 0002](0002-hand-written-front-end-typed-ast.md) already provides both. Where its narrative chunks or locator coverage differ from ANTLR's boundaries, that is by design under this ADR, not a recorded Deviation: neither is part of the structural comparison.
- Elmforge's ELM JSON is larger than the translator's for the same Library. Consumers that need the smaller form drop fields at output time.
- The decisions are recorded on [Target translator options and normalization rules](https://github.com/mgramigna/elmforge/issues/12).
