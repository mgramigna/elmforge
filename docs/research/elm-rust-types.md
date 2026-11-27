# Generating Rust ELM types from the ELM schemas

Research for [#7](https://github.com/mgramigna/elmforge/issues/7) (child of map #1), feeding [ELM representation in Rust](https://github.com/mgramigna/elmforge/issues/14). Date: 2026-11-27.

**Question.** How should Elmforge's Rust ELM types be generated or written from the ELM schemas? This covers the 1.5.3, 2.0 and translator XSDs (size, inheritance, abstract types), the XSD-to-Rust options, serde strategies for ELM JSON, and what carries over from Efficacy. The output is ELM JSON only, compared with the Reference Translator's ELM JSON after normalization.

## Summary

- **Generate the types with a small custom tool in the repo, and check the output in.** No Rust XSD crate produces JSON-shaped types. `xsd-parser` 1.8.0 (the only maintained XSD→Rust generator) renders XML-flavoured serde (`@attr`, `$text`) and models abstract types as `Box<dyn Trait>`. The translator itself uses a custom 1,352-line XSD→Kotlin generator, which supports this approach.
- **The schema is small and shallow.** ELM 1.5.3 has 248 named complex types (11 abstract), 9 anonymous `Library` section types and 5 enums. That includes 198 concrete `Expression` kinds and 5 concrete `TypeSpecifier`s. The deepest chain is 4 below `Element` (`Add < BinaryExpression < OperatorExpression < Expression < Element`). There are no substitution groups and no `xs:group`s.
- **The translator does not emit exactly 1.5.3 or exactly 2.0.** It builds from its own XSD copy (Apache-2.0): 1.5.3 plus `Search`, the three retrieve filter elements, `ParameterTypeSpecifier`, and a typed `annotation` (`CqlToElmBase`). It also drops the deprecated `ChoiceTypeSpecifier.type` and `TupleElementDefinition.type`. 2.0 adds 27 types. The published 2.0 `library.xsd` is not even valid XSD (an `<xs:extension>` with no `base`).
- **`type` appears only when the runtime class differs from the declared element type.** Every node in an abstract position (`Expression`, `TypeSpecifier`, `SortByItem`, `RelationshipClause`, `CqlToElmBase`) is tagged. `ExpressionDef`, `OperandDef`, `AliasedQuerySource`, `TupleElement` and the `Library` root are not. `FunctionDef` in `statements.def` is tagged. Only 3 slots mix tagged and untagged values.
- **Serialization is mechanical and predictable.** Key order is `type`, then attributes (base-first), then child elements (base-first). Absent optional attributes and children are omitted. Every repeated element is always written, even as `[]` (e.g. `"annotation":[]` on every `Element`, `"signature":[]`). QNames are written as `{uri}local`. `xs:decimal` becomes a bare JSON number. `Literal.value` is always a string.
- **XSD defaults are not used to decide output.** The translator writes an attribute that has an XSD default only when it set one explicitly. For example, `accessLevel:"Public"`, `strict:false` and `distinct:true` appear on some nodes and not on others. Model these as `Option<T>`, not as defaulted values.
- **The tagging rules map directly onto plain serde.** Use `#[serde(tag = "type")]` enums per abstract base (it writes `type` first, as the translator does). Use one untagged two-arm enum for `ExpressionDef | FunctionDef`. Add `skip_serializing_if = "Option::is_none"` on optional fields, and no skip on `Vec`s. Runtime dependencies are `serde` and `serde_json` (both support `no_std`+`alloc` and build for wasm32). A 200-variant tagged enum compiled in about 3 s in release.
- **serde_json's default recursion limit (128) is hit by real ELM.** A 70-term `or` chain gives translator JSON nested 145 deep, and both typed and `Value` parsing then fail with "recursion limit exceeded". Emission is not affected, but the Differential Test harness (#17) needs `unbounded_depth` (plus a stack-growth strategy) or a non-recursive comparison.
- **Efficacy has no committed codegen.** Its `main` is a single `init` commit. Its plan is the research note `docs/research/elm-schema-sources.md` (branch `research/elm-schema-sources`): generate from the XSD, one discriminated union per abstract base, output checked in. Its JSON-shape findings carry over directly; its Effect-specific details do not.

## Sources

| Tag | What | Revision |
| --- | --- | --- |
| X15 | ELM XSDs, CQL 1.5.3 | `HL7/cql` @ `9c8135ad` `input/images/elm/schema/` → `.cache/spec-src/elm-1.5.3/schema/` (pinned in `tools/spec/sources.json`) |
| X20 | ELM XSDs, CQL 2.0.0 | `https://cql.hl7.org/R2/full-ig.zip` → `spec/v2.0.0/elm/schema/` (generated, gitignored) |
| XCF | Translator's XSD copy | `cqframework/clinical_quality_language` @ `6ce7dfc5` (v5.7.0, `references.toml`) `schemas/elm/` (Apache-2.0, root `LICENSE`) |
| KT | Translator's XSD→Kotlin generator | same commit, `build-logic/src/main/kotlin/XsdKotlinGenTask.kt`; wired in `elm/build.gradle.kts` (`generateElmKotlinSource`, input `schemas/elm/library.xsd`) |
| NPM | Translator as published JS | `@cqframework/cql@5.7.0` on npm; registry `gitHead` = `6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8` (exact match). Run under Node to observe real output |
| XP | `xsd-parser` | `Bergmann89/xsd-parser` tag `xsd-parser-v1.8.0` @ `e4f76790` |
| EF | Efficacy | `mgramigna/efficacy` `main` @ `be078335` (only commit: `init`); branch `research/elm-schema-sources` @ `26d3bbb7` |
| SP | CQL spec, Physical Representation | `spec/v2.0.0/sections/07-physicalrepresentation/index.md` (https://cql.hl7.org/07-physicalrepresentation.html) |
| SJ | serde_json 1.0.154 | `~/.cargo/registry/src/.../serde_json-1.0.154/` (crates.io source) |

Counting scripts and the translator harness are in [`elm-rust-types/scripts/`](elm-rust-types/scripts/); the serde experiment is in [`elm-rust-types/serde-exp/`](elm-rust-types/serde-exp/). Both are throwaway and hard-code `/tmp` paths.

## 1. The schemas: size, inheritance, abstract types

Counts come from parsing the `urn:hl7-org:elm:r1` files (`expression.xsd`, `clinicalexpression.xsd`, `library.xsd`) plus `cqlannotations.xsd`. Two files are excluded. `types.xsd` is the separate `urn:hl7-org:elm-types:r1` System-type namespace: `library.xsd` never includes it, and its names (`Code`, `Interval`, `Tuple`…) clash with ELM node names. `modelinfo.xsd` is Model Info, not ELM.

| | X15 (1.5.3) | XCF (translator v5.7.0) | X20 (2.0.0) |
| --- | --- | --- | --- |
| Named complex types (abstract) | 248 (11) | 254 (12) | 275 (13) |
| Anonymous complex types (Library sections) | 9 | 9 | 11 |
| Simple (enum) types | 5 | 5 | 5 |
| Concrete `Expression` subtypes | 198 | 199 | 206 |
| Concrete `TypeSpecifier` subtypes | 5 | 6 | 5 |
| Concrete `Element` subtypes | 228 | 233 | 245 |
| Max depth below the root | 4 | 4 | 4 |
| Types at max depth | 122 | 122 | 125 |
| `substitutionGroup` / `xs:group` / `attributeGroup` | 0 / 0 / 0 | 0 / 0 / 0 | 0 / 0 / 0 |
| `mixed="true"` types | `Narrative` | `Narrative` | `Narrative` |
| `xs:attribute` / `xs:element` declarations | 159 / 165 | 174 / 169 | 201 / 203 |

- **Abstract types in 1.5.3:** `Element`, `Expression`, `OperatorExpression`, `UnaryExpression`, `BinaryExpression`, `TernaryExpression`, `NaryExpression`, `AggregateExpression`, `TypeSpecifier`, `RelationshipClause`, `SortByItem`. XCF adds `CqlToElmBase`. X20 adds `CqlToElmBase` and `TypeInfoDef`.
- **Concrete `Expression`s by immediate base (1.5.3):** UnaryExpression 60, BinaryExpression 56, Expression (direct) 34, OperatorExpression (direct) 25, AggregateExpression 16, NaryExpression 5, TernaryExpression 1, ExpressionRef 1 (`FunctionRef`). These match Efficacy's independent count (EF research note, "Which XSD matches which CQL version").
- **Concrete types that have subtypes:** `ExpressionDef → FunctionDef`, `ExpressionRef → FunctionRef`, `AliasedQuerySource → RelationshipClause → With/Without`, `Locator → CqlToElmError` (XCF also has `Property → Search`). These are the only places where a concrete class is also a base class.
- **Roots that are not `Element` (1.5.3):** `TupleElement`, `InstanceElement`, `VersionedIdentifier`, plus the annotation types (`Annotation`, `Tag`, `Locator`, `Narrative`, `CqlToElmInfo`). Nodes of these types carry no `localId`/`annotation`, and the translator output confirms it (e.g. `{"name":"a","value":{…}}` for a tuple element).
- **Primitive types used:** `xs:string` (91 uses in X15), `xs:QName` (15: `resultTypeName`, `valueType`, `NamedTypeSpecifier.name`, `asType`, `isType`, `toType`, `classType`, `dataType`, `relatedDataType`, `operandType`, `parameterType`), `xs:boolean` (9), `xs:int` (4, `Locator` line/char), `xs:anyURI` (3), `xs:decimal` (1, `Quantity.value`), `xs:anySimpleType` (1, `Literal.value`), `xs:anyType` (1, `Element.annotation` in X15/X20).
- **Attributes with XSD defaults (X15):** `accessLevel="Public"` on six `*Def` types, `As.strict=false`, `AggregateClause.distinct=false`, `ReturnClause.distinct=true`, `IncludeDef.mediaType="application/elm+xml"`.

Inheritance is wide (60 types share `UnaryExpression`) but shallow, and it is **single inheritance by `complexContent/extension` only**. That is the easy case for codegen: each concrete struct gets its ancestors' fields copied in, and each abstract base becomes a sum type.

### 1.5.3 vs XCF vs 2.0 (version-gate inputs)

From a type-by-type diff of the parsed XSDs (`scripts/xsddiff.py`):

- **XCF − X15:** new `Search` (extends `Property`), `CodeFilterElement`, `DateFilterElement`, `OtherFilterElement`, `ParameterTypeSpecifier`, `CqlToElmBase`.
  - `Retrieve` gains `includedIn` and the `codeFilter`/`dateFilter`/`otherFilter` elements.
  - `IncludeElement` gains `includeFrom`. `CqlToElmInfo` gains `signatureLevel`.
  - `Annotation`, `Locator` and `CqlToElmInfo` extend `CqlToElmBase`. `Element.annotation` changes from `xs:anyType` to `a:CqlToElmBase`.
  - **Removed:** the deprecated `ChoiceTypeSpecifier.type` and `TupleElementDefinition.type` children.
- **X20 − X15** (also in `spec/v2.0.0/r2-changes.md`, "ELM schema diff (1.5.3 → 2.0.0)"):
  - New expressions: `Comparable`, `EquivalentContains`, `EquivalentIn`, `CodeSystemContains[Any]`, `ValueSetContains[Any]`, `Search`.
  - New types: the retrieve filter elements, `DirectiveDef`, and the `*InfoDef` family (`InfoDef`, `TypeInfoDef`, `ClassInfoDef`, …).
  - New attributes: `Union`/`Intersect`/`Except` gain `all`/`ordered`, `Repeat` gains `all`, `UsingDef` gains `name`, `IncludeDef` gains `bind`.
  - Cardinality changes: `Concept.code` and `ConceptDef.code` drop to `minOccurs=0`.
  - X20 keeps `annotation` as `xs:anyType` and keeps the deprecated `type` children.
- **X20 − XCF:** 22 types that XCF lacks, including all 7 new 2.0 operators. XCF has `ParameterTypeSpecifier` and X20 does not. So **the pinned translator cannot emit any 2.0-only operator**, and Differential Tests cannot cover them (same conclusion as EF's note).
- **X20 is malformed:** `spec/v2.0.0/elm/schema/library.xsd` around line 214 declares `TypeInfoDef` with `<xs:complexContent><xs:extension>` and **no `base` attribute**. XSD requires `base`, so a strict XSD processor rejects the 2.0 schema as published. A custom reader would need a special case. This is another reason not to make X20 the generator input.

**Version gate implication:** the gate covers about 15 node types and a handful of attributes. Generating one type set (XCF ∪ the X20 additions) and tagging each 2.0-only type or attribute with a `since: 2.0` marker is simpler than two generated trees. The lowering pass rejects marked nodes in 1.5.3 mode. Since the translator is the oracle, XCF (not X15) defines what "1.5.3 output" looks like in practice. The emitted shape should follow XCF, including the typed annotations and the absence of the deprecated `type` children.

## 2. What the Reference Translator actually serializes

The spec gives only four rules (SP, "Schemata"):

1. Elements and attributes become JSON keys of the same name.
2. A `type` key is added "when necessary to distinguish the type".
3. QNames become `{namespace}local`.
4. Mixed content is "not supported".

The real format is defined by KT's generated `toJsonObject`. The writer is just `buildJsonObject { put("library", library.toJsonObject(false)) }` with no post-processing (`elm/src/commonMain/.../serializing/ElmJsonLibraryWriter.kt`; `CqlTranslator.convertToJson` in `cql-to-elm/.../CqlTranslator.kt` ~L244). I confirmed each point below by running NPM (the same commit compiled to JS) on small libraries (`scripts/t1.cql`, `t2.cql`).

### 2.1 Discriminator

- KT `toJsonObject(withType)` first dispatches with `when (this) { is <DirectSubtype> -> return this.toJsonObject(true) }` (KT L1036–1041). It then writes `entries["type"] = <complexType.name>` only if `withType` (KT L1048–1053). Child elements are always serialized with `toJsonObject(false)` (KT L1088ff).
- So **`type` is present iff the runtime class is a strict subtype of the slot's declared type.** It equals the XSD complexType name, never namespaced.
- Observed output: `{"type":"FunctionDef","name":"Inc",…}` next to `{"name":"A","context":"Unfiltered","accessLevel":"Private",…}` for an `ExpressionDef`. Query `source` items have no `type`, while `relationship` items have `"type":"With"`. `sort.by` items have `"type":"ByDirection"`. Library-level annotations have `"type":"CqlToElmInfo"` / `"CqlToElmError"`.
- Slot types that are polymorphic (XCF, `scripts/polys.py`): `Expression`, `TypeSpecifier`, `SortByItem`, `RelationshipClause`, `CqlToElmBase` (all abstract, so always tagged). The concrete-with-subtypes cases are `ExpressionDef` (slot `statements.def`), `AliasedQuerySource` (slot `source`) and `Locator` (slot `Annotation.locator`). Only these 3 slots can hold a mix of tagged and untagged objects, and in practice only `statements.def` does.
- On read, KT dispatches on `type` across **all transitive** subtypes (`getAllSubtypes`, KT L621, used at L913–925). An unknown `type` in an abstract slot is an error (L934). In a concrete slot it silently falls back to the declared class.

### 2.2 Field order

`toJsonObject` writes, in order (KT L1046–1113):

1. `type`, if needed.
2. All attributes, inherited first (root→leaf), then own (`getInheritedAttributes + getOwnAttributes`, L1055).
3. All child elements, inherited first, then own.

The map is `mutableMapOf` (insertion-ordered), so the order survives to the string. Observed for a `FunctionDef`:

```
type, localId, locator, resultTypeName, name, context, accessLevel, annotation, expression, operand
```

and for a `Literal`: `type, localId, locator, resultTypeName, valueType, value, annotation`.

`Element`'s own fields are therefore **split**: its attributes (`localId`, `locator`, `resultTypeName`) come before the subclass's attributes, and its elements (`annotation`, `resultTypeSpecifier`) come after them. A single `#[serde(flatten)] element: ElementFields` cannot reproduce that order. Two flattened groups (attributes, elements) or fully expanded fields per struct can.

Key order should not matter for Differential Tests. JSON objects are unordered, and the translator's own JSON tests compare with `JSONAssert.assertEquals(expected, actual, true)`: strict mode checks array order and rejects extra keys, but ignores object key order (`elm/src/jvmTest/.../serializing/CMS146JsonTest.kt` L44). Their expected fixtures still use an old Jackson ordering with `type` near the end. Matching the translator's order is still cheap, and it makes raw diffs readable.

### 2.3 Defaults, empty arrays, optional metadata

- **Repeated elements are always written**, as `JsonArray(this._x?.map{…} ?: emptyList())` (KT L1088). Observed: `"annotation":[]` on every `Element`; `"signature":[]` on `FunctionRef`, `As` and `Date`; `"let":[]` and `"relationship":[]` on `Query`; `include`/`codeFilter`/`dateFilter`/`otherFilter` `[]` on `Retrieve` (CMS146 fixture). Anonymous wrapper types (`usings`, `statements`…) and `TupleElement` are not `Element`s, so they have no `annotation`.
- **Optional attributes and single elements are omitted when null** (`this.x?.let { … }`, L1057–1075, L1100ff).
- **XSD defaults:** for an attribute with a default, KT writes the backing field `_attr` only if it was set (L1057–1067). The getter returns the default otherwise (L413–470). The output therefore depends on what the translator chose to set:
  - `accessLevel:"Public"` on user `define`s, but no `accessLevel` on the implicit `Patient` context def (CMS146 fixture).
  - `"strict":false` on `As`.
  - `"distinct":true` on `ReturnClause`.

  Elmforge's model must be able to say "explicitly Public" vs "absent". Use `Option<AccessModifier>` / `Option<bool>`.
- **Option-gated metadata:** `localId`, `locator`, `resultTypeName`/`resultTypeSpecifier` and `annotation` content are stripped by an `ElmEditor` pass unless `EnableAnnotations`/`EnableLocators`/`EnableResultTypes` is set (`cql-to-elm/.../CqlCompiler.kt` L162–164). `REMOVE_ANNOTATION` also drops `localId` (in the no-options run there is no `localId` anywhere). With the options on, `Library` itself gets a `localId`.
- **`resultTypeName` vs `resultTypeSpecifier`:** with `EnableResultTypes`, named types use `resultTypeName` (QName). Structured types (list/interval/tuple/choice) use a `resultTypeSpecifier` subtree with its own `localId`s (observed on `Query`, `AliasedQuerySource`, `ExpressionRef`).
- `signature` depends on `signatureLevel` (`None`/`Differing`/`Overloads`/`All`, default `Overloads`, recorded in `CqlToElmInfo.signatureLevel`).

### 2.4 Value encodings

- **QName:** `JsonPrimitive(it.toString())` (KT L180). That uses `javax.xml.namespace.QName.toString()` on the JVM (`shared/src/jvmMain/.../QNameJvm.kt`) and `QNameJs.toString()` elsewhere, which returns `"{$namespaceURI}$localPart"`, or just `localPart` when the namespace is empty (`shared/src/commonMain/.../QNameJs.kt` L25–28). The prefix is never written. Examples: `"{urn:hl7-org:elm-types:r1}Integer"`, `"{http://hl7.org/fhir}Condition"`. The reader also accepts a bare local name (`shared/.../serializing/Json.kt` `jsonStringToQName`).
- **`xs:decimal`** (only `Quantity.value`): `JsonUnquotedLiteral(it.toPlainString())` (KT L165–174), a bare number with BigDecimal plain formatting. Fixtures show `"value" : 3`. Rust would need either `serde_json`'s `arbitrary_precision` feature (`SJ Cargo.toml` features) or a newtype that writes a pre-formatted number string through `serde_json::value::RawValue` (`raw_value` feature). Getting the text exactly right (`5.0` vs `5`) is a decision for #12.
- **`Literal.value`** is `xs:anySimpleType`, mapped to `String` (KT L59, L141). It is always a JSON string: `"value":"3.0"`, `"1"`, `"x"`.
- **Booleans and ints** are JSON booleans and numbers. **Enums** are strings (`"Public"`, `"desc"`, `"semantic"`).
- **Annotations / `Narrative`:**
  - The `Annotation` node is `{"type":"Annotation","t":[],"s":{"r":"206","s":[{"value":["","define function Inc(x Integer): "]},{"r":"211","s":[…]}]}}`.
  - The mixed content is handled by hand in `Narrative.kt` (`addNarrativeContentToJson`): if any child is text, the content goes into `"value":[string|object…]`; otherwise into `"s":[object…]`.
  - `Narrative` is the only mixed type, and it needs a hand-written serializer in Rust as well.

## 3. XSD-to-Rust options

| Option | Inheritance | Abstract types / `type` tag | JSON fit | Verdict |
| --- | --- | --- | --- | --- |
| **`xsd-parser` 1.8.0** (build-dep) | Flattens base fields into derived structs (XP `tests/feature/extension_base_multilayer/expected/default.rs`) | Abstract or subclassed types become "dynamic types": `pub struct AnimalType(pub Box<dyn AnimalTypeTrait>)` (XP `tests/feature/dynamic_type/expected/default.rs`). `OptimizerFlags::CONVERT_DYNAMIC_TO_CHOICE` turns them into an enum (`default_optimized.rs`). Polymorphism is driven by `xsi:type` | Serde steps target XML: attributes are renamed `@name`, text `$text`/`$value` (XP `src/pipeline/renderer/steps/serde/quick_xml.rs` L442, L470). Dynamic types render only as `Box<dyn …>` (L121–157) with no JSON `type` tag | Wrong output shape. Would need a custom `RenderStep` that rewrites most of the rendering, while keeping a large generator dependency. Its 1.7/1.8 changelog shows frequent breaking renames |
| `xsd-parser-rs`, `yaserde` | — | — | XML-only | `xsd-parser-rs` is unmaintained (no current crate) and was the predecessor of `xsd-parser` (XP README) |
| `xml_schema_generator` | infers from **XML instances**, not XSD | — | XML | Not applicable |
| `typify` (JSON Schema → Rust) | — | via `oneOf` | JSON | No ELM JSON Schema exists (EF note, "What does not exist"). Writing XSD→JSON Schema is a custom tool anyway |
| **Custom generator** (Rust `tools/` binary or a script) | Copy ancestor fields (attributes and elements kept in separate groups to preserve order) | One `#[serde(tag="type")]` enum per abstract base, with variants for all concrete transitive subtypes; untagged wrapper for concrete-with-subtypes slots | Exact: we control the JSON shape | **Recommended.** KT shows the XSD is sufficient. The X15 schema uses only `complexContent/extension`, `sequence`, `attribute`, `simpleType` enumerations and one `mixed` type, so a small reader covers it |
| Hand-written | — | — | Exact | Viable: about 140 of 198 expressions are unary/binary/nary/aggregate one-liners via a macro. But it re-derives cardinalities and attributes that the XSD states, and drift goes unnoticed unless an XSD coverage test exists, which is most of a generator anyway (EF note, "Rejected alternative") |

**Build-time vs checked-in.** Prefer checked-in output from a `tools/` generator, plus a CI check that regenerating gives no diff. Reasons:

- `build.rs` codegen adds an XML parser as a build dependency and slows every clean build.
- Generated code that only exists in `OUT_DIR` is hard to read or review.
- The schema input changes about once per spec release.
- CLAUDE.md's lint gates (clippy pedantic, rustdoc) then apply to visible code.

The generator can be a dev-only Rust binary using `roxmltree` or `quick-xml`, or a Node script beside `tools/spec/` (which already parses XSDs for the r2 diff, per EF). Its dependencies never reach the runtime.

**Generator input and licensing.** Generate from **XCF** (Apache-2.0, matches what the oracle emits), then add the about 15 X20-only types by hand or from a small overlay file. X20/X15 are © HL7 (THIRD_PARTY_NOTICES.md; CLAUDE.md says spec files stay gitignored). Generating checked-in code from them raises the derivative-work question EF already flagged. Generating from XCF avoids it. XCF needs an Apache-2.0 notice entry if its XSDs are vendored.

## 4. serde strategy (experiment results)

The experiment is `serde-exp/` (serde 1.0.229, serde_json 1.0.154, rustc 1.96.1, release build). It uses a 201-variant `#[serde(tag="type")]` `Expr` enum with `Box` recursion, a flattened attribute group and an untagged `Def` enum.

- **Internally tagged enum = the ELM discriminator.**
  - Serialization writes `type` **first** (`{"type":"Op7","localId":"3",…}`), matching the translator.
  - Deserialization accepts `type` anywhere in the object. The old Jackson fixtures put it last, and parsing them worked.
  - An unknown tag gives `unknown variant 'Nope', expected one of …`.
  - Unknown fields are ignored unless `deny_unknown_fields` is set. That attribute is incompatible with `flatten` (serde docs, "container attributes"), so it rules out flatten if strict decoding is wanted.
- **`ExpressionDef | FunctionDef`:** `#[serde(untagged)] enum Def { Function(TaggedFn), Expr(ExpressionDef) }` round-trips `[{"name":"A"},{"type":"FunctionDef","name":"F"}]`. Only three slots need this (§2.1). Untagged must try `FunctionDef` first, otherwise an `ExpressionDef` arm that ignores unknown keys swallows `FunctionDef`s.
- **Optional fields:** without `skip_serializing_if = "Option::is_none"`, serde writes `"fluent":null`, which the translator never emits. Every `Option` field needs it, which is easiest to guarantee by generating the code. **`Vec` fields need no skip and `#[serde(default)]` on read**, which matches "always write `[]`".
- **Field order:** serde_json writes struct fields in declaration order, so generated declaration order (attributes root→leaf, then elements root→leaf) reproduces §2.2 exactly. `flatten` writes the flattened fields at the flatten point, but it switches the struct to map-based (de)serialization and buffers content on read. Expanding fields in the generator avoids both.
- **Cost:** release build of the 201-variant enum took 10 s from clean (including deps) and 2.7 s incremental.
  - Parsing 13.5 MB of tagged ELM-like JSON: 170 ms typed vs 321 ms into `serde_json::Value`. Writing it: 41 ms.
  - The tagged path buffers each object into serde's internal `Content` before dispatching. That costs on read only, and reading is test-side for Elmforge.
- **Recursion limit:**
  - serde_json's `Deserializer` starts with `remaining_depth: 128` (SJ `src/de.rs` L63). It can be lifted only with the `unbounded_depth` feature plus `disable_recursion_limit()` (L215), which the docs pair with `serde_stacker` to avoid stack overflow.
  - A chain of 130 nested unary nodes fails with "recursion limit exceeded" in both typed and `Value` parsing.
  - A real translator output for `define X: true or true or … (70 terms)` nests **145** deep, because each binary level adds an object plus an `operand` array.
  - The deepest of the 40 translator JSON fixtures in XCF is 33.
  - Serialization has no limit but recurses on the native stack, which matters on wasm32 (small default stack).
- **wasm32:** serde and serde_json support `no_std` with `alloc` (SJ `Cargo.toml` features `alloc`, `std` default). Neither has platform code. Codegen tools stay dev-only, so no new runtime dependency is needed beyond `serde` + `serde_json`.

### Suggested generated shape (for #14)

```rust
// one per abstract base; variants = all concrete transitive subtypes
#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Expression { Add(Add), Literal(Literal), FunctionRef(FunctionRef), /* … 198 */ }

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Add {
    // Element attributes
    #[serde(skip_serializing_if = "Option::is_none")] pub local_id: Option<LocalId>,
    #[serde(skip_serializing_if = "Option::is_none")] pub locator: Option<Locator>,
    #[serde(skip_serializing_if = "Option::is_none")] pub result_type_name: Option<QName>,
    // Element elements, then OperatorExpression, then BinaryExpression elements
    #[serde(default)] pub annotation: Vec<CqlToElmBase>,
    #[serde(skip_serializing_if = "Option::is_none")] pub result_type_specifier: Option<TypeSpecifier>,
    #[serde(default)] pub signature: Vec<TypeSpecifier>,
    #[serde(default)] pub operand: Vec<Expression>, // XSD: exactly 2
}
```

Hand-written support types:

- `QName`: serialize as `{uri}local`, parse both forms.
- The decimal newtype.
- `Narrative` with a custom `Serialize`.
- `Box` at recursive edges.

One design choice for #14: whether the compiler builds these serde structs directly or lowers from its own IR into them. The serde model is a faithful wire format. It is not necessarily a good IR (e.g. `operand: Vec` for an exactly-2 binary).

## 5. What Efficacy did, and what carries over

- **No codegen exists in Efficacy.** `main` at `be078335` has one commit, `init` (2026-11-24). `packages/engine/src/index.ts` is the only source, and nothing references the XSDs outside `tools/spec/` (searched with `grep -ril xsd`). The "generate Effect Schemas from the XSDs" work is a **recommendation** in `docs/research/elm-schema-sources.md` on branch `research/elm-schema-sources` (`26d3bbb7`, "Research: ELM schema sources for decoding (#5)").
- **Carries over unchanged** (all reconfirmed above against XCF/KT/NPM):
  - The X15/X20/XCF counts (198/206/199 expressions).
  - "XCF matches neither version".
  - The `type`-only-when-subtype rule and the `ExpressionDef | FunctionDef` case.
  - Always-present empty arrays.
  - `Literal.value` as a string, QName as `{uri}local`, decimals unquoted.
  - The `Narrative` encoding.
  - The option-gated metadata table.
  - The licensing recommendation (generate from XCF and add the 2.0 types).
  - "Generate, check in, one union per abstract base".
- **Does not carry over:** Effect specifics (`Schema.suspend`, `onExcessProperty`, the sentinel-indexed union decoding, the decode benchmark), and the decoder-side leniency (accepting string-or-number decimals, unknown keys). Elmforge is an **emitter**. Its hard requirement is producing the translator's exact shape, including when to omit vs write `[]`, explicit defaults, and `type` placement, which a decoder can ignore. Leniency matters only in the Differential Test reader.
- **New since EF:** the emitted key order (§2.2), explicit-vs-default attributes (§2.3), the X20 `TypeInfoDef` XSD defect, XCF's removal of the deprecated `type` children, `xsd-parser`'s unsuitability, and the serde_json depth limit.

## Open points for downstream tickets

- **#14:** whether the serde model is the compiler's IR or a separate lowering target; the decimal formatting newtype; whether `operand` arities are encoded in types (fixed arrays for Binary/Ternary would still serialize as JSON arrays).
- **#12:** normalization should treat object key order as insignificant and keep array order. It probably should not drop empty arrays, since Elmforge can match them exactly. It should strip or compare `CqlToElmInfo.translatorVersion`, as `CMS146JsonTest` does with a regex, and pin `signatureLevel` and the `Enable*` options.
- **#17:** parse translator JSON with `unbounded_depth` + `serde_stacker` (or an iterative comparer). Otherwise long boolean chains crash the harness.
