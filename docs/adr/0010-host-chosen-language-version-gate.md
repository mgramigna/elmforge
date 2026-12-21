# The host chooses the Language Version; 1.5 code keeps its meaning

Neither CQL 1.5.3 nor 2.0 lets a Library declare its [Language Version](../../GLOSSARY.md). 2.0's trial-use directives (`#Name: 'value'`) define only `DefaultComparisonPrecision`, and emitted ELM records no version: the Reference Translator always writes `schemaIdentifier` `urn:hl7-org:elm`/`r1`, and its `compatibilityLevel` (1.3, 1.4, or 1.5, with no 2.0 level and no 2.0 grammar) appears only in `CqlToElmInfo`, which ADR 0004 drops. So the Language Version is a **compile option**, part of the option set that the per-call cache is bound to ([Model Info ingestion and library resolution](https://github.com/mgramigna/elmforge/issues/15)). It is a closed choice of `1.5` (meaning 1.5.3) or `2.0`, defaulting to `1.5`, and it applies to the root Library and every included Library. Elmforge never infers it from source, directives, or a media type. A host that has a `version=` media-type parameter maps it to the option. The translator's 1.3 and 1.4 levels aren't supported, and Oracles stay at `compatibilityLevel` 1.5.

## Rules

- **Lexer:** one keyword table per Language Version. Under 1.5, the 2.0 soft keywords (`bind conversion explicit extends identifier implicit key label path primary related retrievable type`), the 2.0-reserved `ordered`, and the `~in`, `~contains`, and `#` tokens don't exist (except that a `#` before the first declaration, which 1.5.3 always rejects, is read so that a directive gets the version diagnostic), so 1.5.3 code such as `let path:`, `[Obs] type`, `define type:`, and `X.ordered` keeps its meaning. Under 2.0, when a definition, alias, or `let` is named with one of these words unquoted, the syntax error suggests quoting it.
- **Parser: parse, then decide.** Under 1.5 the parser recognizes a 2.0 construct only where the 1.5.3 parse would fail anyway, then reports one version-gate diagnostic code (span, the feature in the message, a note naming the option) instead of a syntax error. This covers directives, `using A.B` and `using … called`, `include … bind`, empty concept declarations, concept selectors and tuple type specifiers, `define type`, `define context`, and `define … conversion` statements, `~` directly followed by `in` or `contains`, and `union`/`intersect`/`except all [ordered]`. Text that is valid 1.5.3 always keeps its 1.5.3 meaning.
- **Checker:** every System Catalog entry carries a `since` version, and under 1.5 overload resolution never sees 2.0 entries (`Slice`, `MatchesFull`, `Round(Quantity)`, the `~in`/`~contains` operators). If resolution fails and a hidden 2.0 entry would have matched, the checker reports the version-gate diagnostic instead of "unknown function". Local overloads still come first, so a user-defined 1.5.3 `Slice` resolves normally.
- **Lowering is a backstop:** lowering refuses to build an ELM type or attribute that carries a 2.0 version marker (ADR 0005) for a 1.5 compile. That means a gate leaked, so it is an `internal` diagnostic, not a user error. The test-only validator from ADR 0005 checks emitted ELM the same way.

## Empty braces

The [1.5.3 grammar](https://github.com/HL7/cql/blob/9c8135ad96571ecd1a79da2b4dc30a361d007d96/input/images/cql/cql.g4) requires at least one entry in `conceptDefinition`, `conceptSelector` and `tupleTypeSpecifier`. The [2.0 grammar](https://cql.hl7.org/08-a-cqlsyntax.html) makes those entries optional, allowing `concept K: {}`, `Concept {}` and `parameter P Tuple {}`.

The selector rules for tuples, instances and lists are unchanged. In an expression, `Tuple {}` is invalid in both versions. Write `Tuple {:}` or `{:}` for an empty tuple and `TypeName {:}` for an empty instance. In particular, `Concept {:}` constructs an instance even under 2.0. Bare `{}` always constructs an empty list.

## Testing

- Each gated construct gets an Elmforge-owned fixture pair: at 1.5 it must produce the version-gate code at the expected span, and at 2.0 it must get past the gate. The pinned translator has no 2.0 grammar, so 2.0 ELM is checked against expectations written from the specification.
- The 1.5.3 side of the keyword-breaking cases (`let path:`, `[Obs] type`, `X.ordered`) is Differential-Tested against the translator like any other 1.5.3 Library.
- The Conformance Suite tags each group and test with the version it was introduced in. The harness runs a test only when that tag is at or below the compile's Language Version, so the 2.0-tagged tests and groups stay out of the 1.5 run and out of the ratchet, without being counted as expected failures. A separate test runs them at 2.0 and checks both bounds.

## Consequences

- Rejecting `using … called` under 1.5 is a [Deviation](0001-divergence-from-reference-translator.md), because the translator accepts that 2.0 syntax at 1.5 when the alias repeats the model name (see [the differential case](../../tests/corpus/handwritten/model-alias/ModelAlias.cql)).
- Mixing Language Versions in one compile isn't possible. A host that needs both makes two calls.
- The decisions are recorded on [Language-version gate](https://github.com/mgramigna/elmforge/issues/30).
