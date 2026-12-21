# Elmforge

A native Rust compiler for HL7 Clinical Quality Language (CQL), targeting ELM JSON.

Elmforge compiles CQL 1.5.3 Libraries against the System model and external Model Infos (including FHIR 4.0.1). Every test in the CQL 1.5 Conformance Suite and every FHIR 4.0.1 Library in the Measure Corpus compiles to ELM matching the Reference Translator, except where a recorded Deviation explains the difference. [CQL 2.0 support](#cql-20-conformance) is experimental and opt-in.

## Install

macOS or Linux:

```sh
curl --proto '=https' --tlsv1.2 -LsSf https://github.com/mgramigna/elmforge/releases/latest/download/elmforge-cli-installer.sh | sh
```

Windows (PowerShell):

```powershell
powershell -ExecutionPolicy Bypass -c "irm https://github.com/mgramigna/elmforge/releases/latest/download/elmforge-cli-installer.ps1 | iex"
```

Prebuilt archives are also on [GitHub Releases](https://github.com/mgramigna/elmforge/releases), or build from crates.io with Rust 1.96+:

```sh
cargo install --locked elmforge-cli
```

### Usage

```sh
elmforge compile --lib-path cql/ --out-dir elm/ cql/MyMeasure.cql
```

Elmforge bundles the FHIR 4.0.1 Model Info and FHIRHelpers 4.0.1 (`--model-path` and `--lib-path` override them). It writes `<Name>-<version>.json` for each input Library into `--out-dir` and sends Diagnostics to stderr (`--diagnostics json` prints them as JSON on stdout). Run `elmforge compile --help` for all options.

## Why Elmforge

The [Reference Translator](https://github.com/cqframework/clinical_quality_language) from cqframework is the standard CQL-to-ELM compiler (JVM and JS). Elmforge is an independent CQL 1.5.3 compiler that emits compatible ELM JSON, with five key differences:

- **Follows the spec.** Where the Reference Translator diverges from CQL 1.5.3, Elmforge follows the spec. [`tests/deviations.toml`](tests/deviations.toml) records these differences, each backed by a test that fails if the translator changes. Fixes include preserving dynamic value set filters in `Retrieve`, avoiding invalid casts across disjoint choice types, and order-independent overload resolution ([ADR 0008](docs/adr/0008-overload-resolution-without-order-dependence.md)).
- **No ELM on error.** The Reference Translator still writes ELM when it hits an error, putting `Null` in place of failing expressions and storing errors as annotations. Elmforge returns Diagnostics separately and writes no ELM on error. Warnings don't block output ([ADR 0007](docs/adr/0007-diagnostics-outside-elm-no-elm-on-error.md)).
- **Clear Diagnostics.** Stable codes, source spans, and notes printed with source context, without error cascades. `--diagnostics json` emits structured output for editors and CI.
- **Single native binary, embeddable core.** No JVM or Node required; the CLI bundles FHIR 4.0.1 and FHIRHelpers. The compiler core does no I/O, takes sources via a Resolver, and builds for `wasm32-unknown-unknown` ([ADR 0003](docs/adr/0003-host-resolver-boundary.md)).
- **Fast.** See [Performance](#performance).

The Reference Translator is still the better fit if you need ELM XML, older compatibility levels, models not yet tested with Elmforge, or tools that rely on the translator's exact `localId`s and narrative boundaries.

## Performance

Measured on an Apple M3 Max against every other CQL-to-ELM translator (medians; multipliers show how many times slower each translator is than Elmforge):

| Workload | Elmforge | Reference Translator (JS) | Reference Translator (JVM) | Firely (.NET) | fhir-fli (Dart) |
| --- | --- | --- | --- | --- | --- |
| Measure, in-process | 16 ms | 511 ms (32×) | 130 ms (8×) | 425 ms¹ | 59 ms (4×) |
| Measure, CLI cold start | 19 ms | 978 ms (51×) | 783 ms (41×) | 1,254 ms¹ | 140 ms (7×) |
| Conformance Suite (2,043 Libraries), in-process | 37 ms | 6,373 ms (172×) | 4,613 ms (124×) | 9,175 ms (248×) | 314 ms (8×) |
| Conformance Suite, one cold start | 306 ms | 7,037 ms (23×) | 5,549 ms (18×) | 12,730 ms (42×) | 563 ms (2×) |

Measure numbers are means across the 16 FHIR 4.0.1 measures in the Measure Corpus (including their includes and Model Info load). `fhir-fli` skips resolving/type-checking includes and compiles its FHIR model in. ¹Firely fails on 11 of 16 measures; its mean covers the other 5.

See [`tools/bench/`](tools/bench/README.md) to run the suite and [the full M3 Max results](tools/bench/results/apple-m3-max.md) for per-measure and Model Info timings.

## Status

Elmforge is in beta (0.x): the Rust API, CLI flags, and emitted ELM may change between releases.

- **Language Version:** Targets CQL 1.5.3 by default. `--language-version 2.0` opts in to experimental support for [parts of CQL 2.0](#cql-20-conformance). In both versions, a call finds a local function before a System function of that name, and a System method such as `x.matches(p)` comes before a fluent function of its name.
- **Models:** Tested against System and FHIR 4.0.1. Other Model Infos (such as QI-Core) can be loaded with `--model-path`, though no corpus covers them yet.
- **Deviations:** Intentional differences from the Reference Translator are listed in [`tests/deviations.toml`](tests/deviations.toml). Check it before filing a discrepancy.

If a Library fails to compile, differs unexpectedly from the Reference Translator, or crashes Elmforge, please [open an issue](https://github.com/mgramigna/elmforge/issues) with the CQL attached.

### CQL 2.0 conformance

CQL 2.0 support is experimental and opt-in: its behavior and ELM may change as the gaps below are settled. This section keeps four things apart: what compiles and is tested, how Elmforge fills gaps in the publication, what it does not support, and what has run on an engine.

**Compiled and tested.** Each feature has ELM and Diagnostic checks under 2.0, and version checks under 1.5. [Cross-feature tests](crates/elmforge/tests/cross_feature.rs) combine a model Library, a shared Library with a `bind`, and a precision policy, on clean and shared caches.

| Feature | Tests |
| --- | --- |
| [Operators and methods](#operators-and-methods): `Slice`, `MatchesFull`, Quantity `Round`, `Comparable`, `repeatAll`, `select` | [language_version](crates/elmforge/tests/language_version.rs), [quantity_operators](crates/elmforge/tests/quantity_operators.rs), [repeat_all](crates/elmforge/tests/repeat_all.rs) |
| [`~in`, `~contains` and Retrieve comparators](#equivalent-membership-and-retrieves) | [terminology_membership](crates/elmforge/tests/terminology_membership.rs), [retrieve_comparators](crates/elmforge/tests/retrieve_comparators.rs) |
| [`union`, `intersect` and `except` with `all` or `all ordered`](#set-operators) | [set_operators](crates/elmforge/tests/set_operators.rs) |
| [Empty Concepts and Tuple types](#empty-forms) | [empty_forms](crates/elmforge/tests/empty_forms.rs) |
| [Qualified and aliased models](#model-references) | [model_aliases](crates/elmforge/tests/model_aliases.rs) |
| [Parameter binding](#parameter-binding) and [constraints](#parameter-constraints) | [parameter_binding](crates/elmforge/tests/parameter_binding.rs), [parameter_constraints](crates/elmforge/tests/parameter_constraints.rs) |
| [Directives](#directives) and [precision policies across includes](#included-libraries) | [directives](crates/elmforge/tests/directives.rs), [precision_policies](crates/elmforge/tests/precision_policies.rs) |
| Declared [types](#declared-types), [through includes](#types-of-included-libraries), [contexts](#declared-contexts-and-retrievable-types) and [conversions](#declared-conversions) | [declared_types](crates/elmforge/tests/declared_types.rs), [included_types](crates/elmforge/tests/included_types.rs), [declared_contexts](crates/elmforge/tests/declared_contexts.rs), [declared_conversions](crates/elmforge/tests/declared_conversions.rs) |

**Publication gaps.** Where the grammar, guides, schemas and examples disagree or say nothing, the section of each feature gives Elmforge's reading and what it conflicts with. These are Elmforge's choices, not HL7's rulings.

**Unsupported.** These get an `unsupported` Diagnostic and no ELM:

- Only in 2.0: a declared type's `@primaryValueSetPath`; an element's `@oneBased`, `@target`, `@min`, `@max` and `@binding`; a model Library's `@targetUrl`, `@targetVersion`, `@targetQualifier`, `@defaultContext` and `@patientClassIdentifier`; a context key or relationship by a function; and a conversion by a System function.
- In both versions: a namespace-qualified Library name, a Library without a `library` declaration, an external constant such as `%name`, a Retrieve that compares a value set or code system code path with another, `$index` in a query inside a method's argument, and a type written as a String, as in `ofType('Choice<Integer>')`, other than a name, `List` or `Interval`.
- In a Model Info, in both versions: `targetUrl`, a type with a `target`, generic types, and a conversion of a choice type.

**Execution.** Only the cases below have a repeatable run, by `node tools/e2e/run.ts --cql-2`: 8 of 27 match on `@cqframework/cql` 5.7.0. The sections note single checks of Quantity operators, `repeatAll` and `select` on that engine. Everything else in 2.0 is verified as ELM only.

#### Conformance Suite cases

All 27 cases introduced in 2.0 in the [pinned suite](tools/spec/sources.json) compile and have ELM checks. The Reference Translator has no 2.0 mode, so the [2.0 tests](crates/elmforge-harness/tests/cql2_conformance.rs) use independently written expectations alongside the existing 1.5 Oracles. They also apply the suite's version bounds. Of its 2,043 cases, these 27 need 2.0, and 22 of them get a version Diagnostic under 1.5. The other five test the precision of predecessors and successors, and replace five that end at 1.5.3. One ends at 1.3 and never runs. The remaining 2,010 give the same ELM and Diagnostics under both versions.

| Cases | Compiler checks | Runtime matches on `@cqframework/cql` 5.7.0 |
| --- | --- | --- |
| `Slice` | All 10 preserve the list type, source and bounds. Omitted bounds become Integer nulls. | 5 of 10. The engine fails on null starts and mishandles negative indexes. |
| `MatchesFull` | All 3 emit Boolean `Matches` with a full-string pattern and preserve null propagation. | 3 of 3. |
| `~in` and `~contains` | All 9 emit Boolean `EquivalentIn` or `EquivalentContains` with operands in source order and typed nulls. | 0 of 9. The engine cannot load either ELM node. |
| `Predecessor` and `Successor` | All 5 preserve the input precision of Decimal and Quantity literals. | 0 of 5. The engine uses a fixed step of 0.00000001. |

#### Equivalent membership and Retrieves

For list membership by equivalence, write [`'a' ~in { 'A' }`](https://cql.hl7.org/09-b-cqlreference.html#equivalentin) or [`{ 'A' } ~contains 'a'`](https://cql.hl7.org/09-b-cqlreference.html#equivalentcontains). Against a `ValueSet` or `CodeSystem` (named or expression-valued), [`~in`](https://cql.hl7.org/09-b-cqlreference.html#equivalentin-valueset) emits `InValueSet` / `AnyInValueSet` / `InCodeSystem` / `AnyInCodeSystem` and [`~contains`](https://cql.hl7.org/09-b-cqlreference.html#equivalentcontains-valueset) emits `ValueSetContains` / `ValueSetContainsAny` / `CodeSystemContains` / `CodeSystemContainsAny` ([compiler tests](crates/elmforge/tests/terminology_membership.rs)). Elmforge requires a word boundary after each operator to preserve expressions such as `x ~inside`, where `inside` is a name. The 2.0 grammar allows a date or time precision after any membership operator. The [ELM definitions](https://cql.hl7.org/04-logicalspecification.html#equivalentin) for equivalent membership have no precision field, so Elmforge reports a Diagnostic at an explicit precision.

In a Retrieve, 2.0 adds the [`contains`, `~in` and `~contains` code comparators](https://cql.hl7.org/04-logicalspecification.html#codecomparator), written as such in `codeComparator`. `~in` resolves like `in`. `~contains` on a `ValueSet` or `CodeSystem` code path resolves like `ValueSetContains` or `CodeSystemContains`, and on a list like `EquivalentContains`. `contains` is list membership only. Without a comparator, a `ValueSet` or `CodeSystem` code path compares a Code, a Concept or a list of either by `~contains`, so a [direct-reference code can select a negated activity](https://cql.hl7.org/v2.0-changelog.html#contains-in-a-retrieve). A choice-valued path such as QI-Core 6.0.0's `CommunicationNotDone.topic` becomes a `Union` of `~` for its Concept alternative and `~contains` for its value set ([compiler tests](crates/elmforge/tests/retrieve_comparators.rs)). Under 1.5, each is a version Diagnostic at the comparator or, when inferred, at the terminology. The publication leaves gaps that Elmforge fills as follows:

- The grammar's trial-use note names only `~in` and `~contains`, but `contains` is also missing from the 1.5.3 `codeComparator` rule. All three require 2.0.
- The [Author's Guide](https://cql.hl7.org/02-authorsguide.html#filtering-with-terminology) still infers `in` for a value set or code system and `~` otherwise. The change summary's implicit example needs `~contains`. Elmforge infers it only for a value set or code system path with a terminology that is neither, where the older rules never resolve. That includes lists, which the specification does not address.
- A value set or code system terminology against such a path stays unsupported under both versions. The pinned translator has no 2.0 grammar, and at 1.5 rejects the inferred `contains` as unsupported, so these expectations are written from the specification.

#### Operators and methods

The 1.5 ELM schema already contains `Slice` for `Skip`, `Take` and `Tail`. Only calling `Slice` directly as a System function requires 2.0.

Both `MatchesFull(x, p)` and `x.matchesFull(p)` compile to `Matches(x, '^(?:' + p + ')$')`. The [Appendix I mapping](https://cql.hl7.org/16-i-fhirpathtranslation.html#matchesfull) shows bare anchors. Elmforge adds a noncapturing group so both anchors apply to every alternative in patterns like `a|b` without renumbering captures. Ordinary `Matches` passes the pattern through unchanged.

With 2.0 enabled, [`Round`](https://cql.hl7.org/09-b-cqlreference.html#round) accepts a Quantity and optional Integer precision. [`Comparable`](https://cql.hl7.org/04-logicalspecification.html#comparable) tests whether two Quantities have compatible units. Both work as methods, as in `(2.54 'cm').round(1).comparable(1 'm')`. The [compiler tests](crates/elmforge/tests/quantity_operators.rs) check the emitted ELM. The pinned `@cqframework/cql` 5.7.0 engine rejects Quantity rounding and cannot load `Comparable`.

With 2.0 enabled, [`q.item.repeatAll(item)`](https://cql.hl7.org/16-i-fhirpathtranslation.html#repeatall) emits [`Repeat`](https://cql.hl7.org/04-logicalspecification.html#repeat) with `all: true` to request duplicate results. Ordinary `repeat` omits `all` in both versions. Both methods bind `$this` to each item and `$index` to its position. An item's elements take precedence over outer names. The compiler infers the result type by applying the projection twice, so a String-valued `linkId` makes `q.item.repeatAll(linkId)` invalid on the second projection. See [compiler tests](crates/elmforge/tests/repeat_all.rs) and the existing `fhirpath-repeat-element-missing` [Deviation](tests/deviations.toml).

Appendix I defines `repeatAll` only as a method. In 2.0 it takes precedence over same-named fluent functions. In 1.5 a matching user function keeps its meaning. Otherwise a call such as `q.item.repeatAll(item)` produces a Language Version Diagnostic.

Appendix I also changes [`select`](https://cql.hl7.org/16-i-fhirpathtranslation.html#select) to `return all` in 2.0 (FHIR-53904). Its return clause carries `distinct: false` only in 2.0. The pinned `@cqframework/cql` 5.7.0 engine kept both values in `{ 2, 2 }.select($this)` but could not resolve `$this` in a countdown projection with either `repeat` or `repeatAll`. Duplicate retention for `repeatAll` is verified in ELM only.

#### Set operators

With 2.0 enabled, [`union`, `|`, `intersect` and `except`](https://cql.hl7.org/09-b-cqlreference.html#union-1) take `all` to keep duplicates or `all ordered` to keep duplicates and input order, as in `{ 1, 2 } union all ordered { 2 }`. The list `Union`, `Intersect` or `Except` then carries [`all` and, when requested, `ordered`](https://cql.hl7.org/04-logicalspecification.html#union). Without a modifier, both attributes are omitted and the ELM is unchanged from 1.5. A modified chain stays nested as written. Unmodified chains keep the Reference Translator's pairing. [`X.combine(Y, true)`](https://cql.hl7.org/16-i-fhirpathtranslation.html#combine) emits `X union all ordered Y` ([compiler tests](crates/elmforge/tests/set_operators.rs)). Under 1.5, a set modifier produces a Language Version Diagnostic. A modifier on interval operands, `ordered` before `all`, or a repeated modifier is an error. The following choices address gaps in the publication.

- In the Appendix B `Union` examples, `UnionAll` and `UnionAllOrdered` are written with plain `union` but expect different results. Elmforge follows the grammar and treats them as `union all` and `union all ordered`. The signature names `unionAll` and `unionAllOrdered` (and the matching `intersect` and `except` names) appear in no grammar rule, so Elmforge does not add them as functions.
- Appendix I maps `X.combine(Y)` to both `Flatten({ X, Y })` and `X union all Y`. Elmforge keeps the 1.5 `Flatten` translation under both versions. The two-argument example covers only `true`. Elmforge maps `X.combine(Y, false)` to `X union all Y`. The flag must be a Boolean literal because it determines the ELM attributes at compile time.
- Two untyped nulls resolve to the interval overloads without a modifier, as in 1.5. With a modifier, only the list overloads apply, so they become `List<Any>`.

#### Empty forms

CQL 2.0 also accepts `concept K: {}` and `Concept {}` with zero codes, and `Tuple {}` in a type position such as `parameter P Tuple {}`. In either version, write `{:}` for an empty tuple value and `{}` for an empty list. See [ADR 0010](docs/adr/0010-host-chosen-language-version-gate.md#empty-braces) and the [compiler tests](crates/elmforge/tests/empty_forms.rs).

#### Model references

With CQL 2.0, a [model reference](https://cql.hl7.org/03-developersguide.html#data-models-1) can have a namespace, a local alias, or both. For example, `using hl7.fhir.us.core.USCore version '7.0.0' called Core` lets the Library write `context Core.Patient` and `[Core.Encounter]`. The dependency scan and Resolver identify `USCore` in namespace `hl7.fhir.us.core` at version `7.0.0`. The host maps that namespace name to Model Info. The CLI prints the qualified dependency with `elmforge deps` and looks up XML files by the unqualified model name and version. ELM keeps `Core` as the local identifier and uses the Model Info URL in qualified type names ([compiler tests](crates/elmforge/tests/model_aliases.rs)).

#### Parameter binding

With CQL 2.0, an include can [bind the included Library's parameters](https://cql.hl7.org/03-developersguide.html#parameter-binding), as in `include Shared called S bind { AsOf: end of "Measurement Period" }`. The ELM `IncludeDef` carries the values as its `bind` Tuple, and an include without the clause is unchanged ([compiler tests](crates/elmforge/tests/parameter_binding.rs)). A bound value may use the including Library's parameters and System operators. A reference to an expression, a function, a terminology declaration or an included Library, or a Retrieve, is a `parameter/bind-out-of-scope` Diagnostic. Under 1.5 the clause is a Language Version Diagnostic and `bind` stays an ordinary identifier. The publication does not say how a binding is typed, so Elmforge treats each one as an assignment: the name must be a public parameter of the included Library, bound once, and the value must convert implicitly to that parameter's type. The Tuple holds the converted values.

#### Parameter constraints

With CQL 2.0, an expression definition tagged `@constraint: error` or `@constraint: warning` is a [parameter constraint](https://cql.hl7.org/03-developersguide.html#parameter-constraints). The optional `@message` gives the text to report and the optional `@constraintScope` must be `parameter`. The definition keeps all three as tags in its `Annotation`, with or without Source Narrative, and the engine evaluates it: Elmforge never evaluates a constraint, so one that is always `false` or `null` compiles ([compiler tests](crates/elmforge/tests/parameter_constraints.rs)). The body must be Boolean and may use the Library's own parameters and System operators. A Retrieve, or a reference to an expression, a function, a terminology declaration, the context's subject or an included Library, is a `constraint/out-of-scope` Diagnostic at that Retrieve or reference, so data cannot be reached through another definition either. A wrong severity, a `@message` with no text, another scope, a repeated tag, or a `@constraint` on any other declaration is a `constraint/invalid` error at the tag. A `@message` or `@constraintScope` without `@constraint` is a `constraint/tag-ignored` warning and stays an ordinary tag. Under 1.5 all three are ordinary tags. Because these tags carry meaning, Elmforge reads the [comment tags](https://cql.hl7.org/03-developersguide.html#tags) of a declaration with a `@constraint` as published under 2.0: a value runs to the next tag or the end of its comment. Every other declaration keeps the Reference Translator's reading in both versions, which cuts a value at a quotation mark. The 2.0 ELM schema has no element for a constraint and the publication does not say whether a constraint may use other data-free definitions, so Elmforge reads "only has access to local parameters" as it does for a `bind` value.

#### Directives

With CQL 2.0, [directives](https://cql.hl7.org/03-developersguide.html#directives) can come before the `library` declaration, and each stays in the ELM `Library.directives` as written. [`#DefaultComparisonPrecision: 'minute'`](https://cql.hl7.org/03-developersguide.html#defaultcomparisonprecision) gives a precision to every date and time comparison in that Library that names none, in definitions, functions, parameter defaults and `bind` values ([compiler tests](crates/elmforge/tests/directives.rs)). `T before U` then compiles to the same ELM as `T before minute of U`. An explicit precision takes precedence. The default is local to its Library unless an [inclusion behavior](#included-libraries) follows it. Under 1.5 a directive is a Language Version Diagnostic. The publication leaves gaps that Elmforge fills as follows:

- The [grammar](https://cql.hl7.org/08-a-cqlsyntax.html) allows only a string value, while the Developer's Guide writes both `minutes` and `'minutes'`. Elmforge accepts either for `DefaultComparisonPrecision`, singular or plural, and only a string for any other directive.
- The Developer's Guide also puts `default`, `override` or `check included libraries` after the precision, which the grammar does not allow. Elmforge reads the clause after the value or inside the string. Both at once are `directive/invalid`, even if they agree.
- The default applies to the operators whose ELM has an optional `precision`: `same as`, `same or before` and `after`, `before`, `after`, `in`, `contains`, `includes`, `included in`, their `properly` forms, `meets`, `overlaps`, `starts` and `ends`, and the offset and `within` phrases that compile to them. `=`, `~`, `<`, `<=`, `>`, `>=` and `between` have no precision in CQL or ELM and are unchanged. So `T < U` still compares in full where `T before U` compares to the minute.
- Appendix B gives a Date the precisions year to day and a Time hour to millisecond. A default the compared type does not have, such as `minute` for two Dates, does not apply to that comparison.
- `week` is an error, as it is in a comparison. So are any other word and a second `DefaultComparisonPrecision`, even with the same value: these are `directive/invalid`. A directive after any declaration is a syntax error.
- The specification gives no other directive a meaning, not even its own example `#AllowFluent`. Elmforge keeps such a directive in the ELM with a `directive/ignored` warning.
- The logical specification describes `DirectiveDef` as an `Element` with `name` and `version`, and the ELM schema as `identifier` and `value`. Elmforge emits `identifier` and `value`, with the metadata of an `Element`.

#### Included Libraries

`default included libraries` gives the precision to each included Library that specifies none, `override` gives it to all of them, and `check` gives it to those with none and reports any that specify another ([compiler tests](crates/elmforge/tests/precision_policies.rs)). A Library compiled as a root has only its own directive and those of the Libraries it includes, so its ELM can differ from what a Library that includes it needs. `Compilation::included` has the ELM of each included Library that a policy from above changes, or that has a precision conflict as a root which such a policy resolves. The CLI writes these next to the root's ELM; run them with that root. `Compilation::unchanged` names every other included Library: compile it as a root for its ELM. If two inputs need different ELM for one Library, including when one of them needs it unchanged or it is an input itself, the CLI reports `cli/duplicate-output` for the later input; give them separate `--out-dir`s. The specification leaves these points open:

- A policy reaches every Library below the one that sets it, not only its direct includes, whether or not that Library is the root. `override` and `check` hold whatever a Library in between declares. `default` yields to a policy that an included Library sets for its own includes, but passes through a local directive.
- `check` compares precisions, not spelling: `minute` and `minutes` are the same. A conflict is a `directive/precision-conflict` error at the `include` that reaches the Library, labelled with both directives.
- One compilation has one ELM Library for each name and version. If two paths to a Library give it defaults that need different ELM, that is also `directive/precision-conflict`, at the root's `include` of it if there is one, in any include order. Having no default on one path counts. `override included libraries` in the root resolves it. A difference that no comparison in the Library takes, as for FHIRHelpers, is not a conflict.
- A changed Library keeps the `directives` it wrote. Only the `precision` of its comparisons shows the policy, since the ELM schema has no field for it.

#### Declared types

With CQL 2.0, a Library can [define class types](https://cql.hl7.org/03-developersguide.html#defining-class-types), as in `define type Dose extends FHIR.Element { amount Decimal, route String }`. A type may be used before its declaration, in parameters, function operands, selectors, type tests and other types, and has every element of its base types. The ELM [`Library.infoDefs`](https://cql.hl7.org/04-logicalspecification.html#classinfodef) has a `ClassInfoDef` for each type, with its own elements only ([compiler tests](crates/elmforge/tests/declared_types.rs)).

The Library is the model of its types, named by its unqualified name. A reference to `Dose` in the Library `Shared` is `{Shared}Dose` in ELM, and `Shared` is the `ClassInfoDef.namespace`. The version is not part of the name, and there is no `UsingDef`.

A missing base type is `name/unresolved`, a type that extends itself is one `name/circular-reference` for the whole cycle, a second type or element of one name is `name/duplicate`, as is a second value for one element in an instance selector of any class type, and an element that a base type already has is `type/element-redeclared`, even with the same type. A base that is not a class, such as `System.String`, is `type/mismatch`. Under 1.5 a type declaration is one Language Version Diagnostic, and `type`, `extends`, `label` and the other new keywords stay ordinary identifiers.

Elmforge reports these parts as unsupported: the type tag `@primaryValueSetPath`, some [Library tags](#declared-contexts-and-retrievable-types), and the element tags listed below. The publication leaves gaps that Elmforge fills as follows:

- It does not say how a Library's types rank against other models. Elmforge treats the Library as one more model in use. An unqualified name finds its type before a System type of that name, and is `name/ambiguous-type` if a used model has the name too. Write `Shared.Patient` or `FHIR.Patient` to choose.
- The declared name may be qualified. The Library's own name is dropped, so `define type Shared.Dose` declares `Dose`. Any other qualifier is part of the name, as in `define type Patient.Contact`.
- Type names are separate from the names of definitions and parameters, so `define Dose` and `define type Dose` can be in one Library.
- The logical specification requires a base type and the grammar does not. Without `extends`, Elmforge emits `System.Any`.
- The Developer's Guide allows any type specifier after `extends` and always shows a braced list of elements. The grammar allows only a named type and makes the list optional, but not empty. Elmforge follows the grammar, so leave out the braces for a type with no elements of its own.
- The grammar has `label` and `identifier` clauses and the Developer's Guide uses the tags `@label` and `@identifier`. Elmforge accepts either. Giving one twice, or a tag with no value, is `type/metadata-invalid`. As in a Model Info, a label is also a name for the type.
- `ClassInfoDef` has no access level, so a `private` type is in the ELM like any other. A Library that includes it gets `name/private` for the name.
- The Developer's Guide allows metadata tags on an element but names none. Elmforge takes the names from the [Model Info schema](https://cql.hl7.org/elm/schema/modelinfo.xsd) and reads them in the comments between an element and the one before it. `@prohibited: true`, or without a value, makes any use of the element `type/prohibited-element`, as in a Model Info, and is `prohibited` in ELM. Repeating it or giving another value than `true` or `false` is `type/metadata-invalid`, as is any of these tags after the last element. `@oneBased` (unless `false`), `@target`, `@min`, `@max` and `@binding` are reported as unsupported. Any other tag, such as `@description`, stays an ordinary tag in the element's `Annotation`.
- Under 1.5, repeated values in an instance selector still reach ELM, as in the Reference Translator.

#### Types of included Libraries

With CQL 2.0, a Library that declares types is a model for every Library that [includes it](https://cql.hl7.org/03-developersguide.html#model-metadata). After `include ClinicalModel version '1.2.0' called CM`, `CM.Dose` works wherever a type does: in parameters, operands, selectors, `is` and `as`, overloads, and the `extends` and elements of the including Library's own types. Labels and prohibited elements apply there too ([compiler tests](crates/elmforge/tests/included_types.rs)). The Resolver is asked for `ClinicalModel` as a Library, never as Model Info. The including Library's dependency scan lists that `include`, and the scan of `ClinicalModel` lists the models it uses.

In ELM the type is `{ClinicalModel}Dose`, by the name of its Library and not the local name `CM`, so it is one type wherever it is used. The `IncludeDef` has the Library's `path` and, if the `include` asks for one, `version`. There is no `UsingDef`, and the `ClassInfoDef` stays in the ELM of the Library that declares it. Under 1.5 the type declaration gets its Language Version Diagnostic, and references to the type get none.

The publication leaves gaps that Elmforge fills as follows:

- [Identifier resolution](https://cql.hl7.org/03-developersguide.html#identifier-resolution) limits an unqualified name to local and System declarations, while the [algorithm for class names](https://cql.hl7.org/03-developersguide.html#multiple-data-models) searches every model in use and counts an included Library with types as one. Elmforge follows the algorithm for type names. `Dose` finds `CM.Dose`, before a System type of that name, and is `name/ambiguous-type` if a second included Library, a used model or the Library itself has a `Dose` too. A qualified name picks one.
- `private` limits who can name a type. The specification does not forbid a public definition, function or element that has a private type, so an including Library can use such a value and read its elements, but cannot write the type's name. A private type does not make a name ambiguous or hide a System type. It is `name/private` if nothing else has the name.
- A type name in ELM has no version, so one compilation uses one version of each Library that declares types or contexts, as it does of each model. The specification calls an error the simplest answer to [versions that differ through includes](https://cql.hl7.org/03-developersguide.html#data-models-1). Elmforge reports `model/version-conflict` at the `include` that brings in the second version, even if the types are the same. Other Libraries are not affected.
- Including is not transitive. A Library can use a value of a type that only an included Library includes, and needs its own `include` to name the type. The same goes for an external model: the elements that `Dose` inherits from `FHIR.Element` can be read without `using FHIR`, but naming a FHIR type, or converting by FHIR's implicit conversions, needs it.
- Namespace-qualified Library names are still unsupported, so the namespace of a type is always the unqualified Library name.
- A Diagnostic about an element of an included type does not show where that element is declared.

#### Declared contexts and retrievable types

With CQL 2.0, a Library can also [define contexts](https://cql.hl7.org/03-developersguide.html#defining-contexts) and make its types retrievable:

```cql
library Clinic
using FHIR version '4.0.1'
define context Patient of type FHIR.Patient with key { id }
define type Visit { subject FHIR.Reference, reason Concept }
  retrievable
  primary code path reason
  related to Patient by { subject }
```

They work as those of a Model Info do, in that Library and in each one that includes it: `context Patient` and its implicit definition, `[Visit]`, `[Visit: "Reasons"]` with every terminology and comparator, and `[ThisPatient -> Visit]`. The Retrieve has the same ELM too, with `{Clinic}Visit` as its `dataType` and the type's `identifier` as its `templateId`. `Library.infoDefs` gets a [`ContextInfoDef`](https://cql.hl7.org/04-logicalspecification.html#contextinfodef) for each context, and the `ClassInfoDef` of a type has its `retrievable`, `primaryCodePath` and `contextRelationship`. The declarations may come in any order ([compiler tests](crates/elmforge/tests/declared_contexts.rs)).

A context type that is not a class, a primary code path that leads to nothing a terminology filters, such as a Date, and a relationship element that cannot relate to the key are `type/mismatch`. An element that does not exist is `type/unknown-element`, and an unknown context is `name/unresolved`. A second context of one name, or named `Unfiltered`, is `name/duplicate`. A relationship with more or fewer elements than the key is `context/relationship-invalid`. Under 1.5 `define context` is one Language Version Diagnostic.

The publication leaves gaps that Elmforge fills as follows:

- It does not say how to name the context of an included Library. The grammar allows `context <model>.<name>`, and [an included Library with contexts is a model](https://cql.hl7.org/03-developersguide.html#multiple-data-models), so `context C.Patient` works after `include Clinic called C`. Without a qualifier every model in use is searched, as for a type. The same goes for `related to`. As with a used model, ELM keeps the name as written.
- Its own example declares FHIR's `Patient` context again. Contexts of one name and one type are therefore one context, and only a name with two types is `name/ambiguous-type`.
- "It is not legal to declare more than one context with the same type" cannot count the contexts of a Model Info, for the same reason. Elmforge applies it to the contexts of the Library and of those it includes directly, since [contexts are not available through another Library](https://cql.hl7.org/03-developersguide.html#defining-contexts). It is `context/duplicate-type` at the second type in one Library, at the Library's own type if an included Library has a context of it, and at the later `include` for two included Libraries.
- A value may have a type whose Library only another Library includes. Its context is still not available, so `[Between.P -> Visit]` is `retrieve/invalid-context`, with a note that names the Library to include, and a relationship element of that type counts as any other class. The contexts of a Model Info's own types need no `using` there.
- It does not restrict the type of a key, or say whether a context type has to be `retrievable`. Elmforge does neither, as for a Model Info. A key may be a path, such as `id.value`, and a repeated one is `name/duplicate`.
- It does not say what a relationship element may be. Elmforge pairs the elements with the key in order, and takes a value that `=` compares with that part of the key, the subject itself, or another class of a model, such as `FHIR.Reference`, but not the subject of another context. A list or choice needs one such alternative.
- The grammar lets the last name in `{ ... }` be a function's without parentheses, and the Developer's Guide calls one, as in `subject.references()`. Nothing defines what it takes or gives, so a call is `unsupported` at its name. Name the element instead.
- Nothing says how a relationship affects a Retrieve. ELM has it in the `ClassInfoDef`, and the Retrieve is unchanged, as for a Model Info.
- `retrievable` and the primary code path belong to one type and are not inherited, as in a Model Info. `retrievable`, `label`, `identifier` and the code path can each be a clause or a [tag](https://cql.hl7.org/03-developersguide.html#defining-class-types), once. `@retrievable` is `true` without a value. A wrong value is `type/metadata-invalid`.
- [Tags on the Library](https://cql.hl7.org/03-developersguide.html#model-metadata) describe the model, for a Library that declares types or contexts. `@patientClassName` with `@patientBirthDatePropertyName` gives `AgeInYears()` and the like the birth date in a declared context of that class. Without them, a context of a Model Info's type uses that model's birth date. If the Library declares a used model's context again, `context Clinic.Patient` takes the birth date from the tags, `context FHIR.Patient` from FHIR, and `context Patient` from the tags of the Library, else of an included Library, else from the used model. `@strictRetrieveTyping` makes a terminology that does not fit its code path an error, not a warning. `@targetUrl`, `@targetVersion`, `@targetQualifier`, `@defaultContext` and `@patientClassIdentifier` would change what the ELM means, and are `unsupported`.

#### Declared conversions

With CQL 2.0, a Library can also [define conversions](https://cql.hl7.org/03-developersguide.html#defining-conversions), each by a function of its own or of a Library it includes:

```cql
library Dosing
define type Dose { amount Decimal }
define implicit conversion from Dose to Quantity using ToMilligrams
define explicit conversion from Dose to String using Describe
define function ToMilligrams(dose Dose): Quantity { value: dose.amount, unit: 'mg' }
define function Describe(dose Dose): ToString(dose.amount) + ' mg'
```

An implicit conversion applies to the operands of functions and operators, elements, conditions, and lists, element by element, but only where the code has no meaning without it. Declaring one therefore never changes what already compiled. `dose < 5 'mg'` compiles to a `Less` of a `FunctionRef` to `ToMilligrams`. Both kinds work with `convert dose to String`, and nothing else uses an explicit one. A Diagnostic for a value that only an explicit or a `private` conversion fits says so in a note. `Library.infoDefs` gets a [`ConversionInfoDef`](https://cql.hl7.org/04-logicalspecification.html#conversioninfodef) for each declaration, and the order of declarations never matters ([compiler tests](crates/elmforge/tests/declared_conversions.rs)).

The function must take the source type, or a supertype of it, as its only operand and return the target type or a subtype. If not, the Diagnostic is at the function's name: `name/unresolved`, `type/no-matching-overload`, `name/private`, or `type/mismatch` for another result. A function that needs its own conversion, directly or through others, is `name/circular-reference`. Under 1.5 a conversion declaration is one Language Version Diagnostic, and `conversion`, `implicit` and `explicit` stay ordinary identifiers.

The publication leaves gaps that Elmforge fills as follows:

- `ConversionInfoDef` has no field for `implicit` or `explicit`, or for `private`. Those are not in the ELM, but in the Source Narrative. The calls in the ELM are the same with or without them. `functionName` is `<Library>.<function>` as in a Model Info, by the name of the Library and not its local name.
- It says that the types and conversions of a Library [can be used by including it](https://cql.hl7.org/03-developersguide.html#defining-models), without a `using`. The public conversions of a Library therefore apply in each Library that includes it, and only [directly](https://cql.hl7.org/03-developersguide.html#defining-contexts), as for contexts. A `private` one applies in its own Library only.
- A conversion may use a function of a third Library. ELM needs an `IncludeDef` to call it, so a Library that uses the conversion has to include the same version of that Library too, or gets `type/conversion-unavailable`. A public conversion by a `private` function of the same Library is `name/private` where it is declared.
- It says that a declared conversion is used like any other, which would let one change expressions that are valid without it. Elmforge first looks for an interpretation without any declared conversion, over everything the expression could mean: a Date with a conversion to `Interval<Date>` is still a point in `@2021-01-01 1 day before X`, and `ToString(1)` is System's although a local `ToString(t T)` could take the 1. The branches of `if` and `case`, and the elements of a list without a declared type, become a Choice when they have no common type, so they never take one. A `sort` never takes one either, as its ELM has no place for it. Nor does a retrieve whose terminology does not fit its code path, which is only a warning, unless the model has `@strictRetrieveTyping`.
- Where code needs a declared conversion, the interpretation with the fewest is used. Among those, each [ranks](https://cql.hl7.org/03-developersguide.html#conversion-precedence) as one of a Model Info: by whether the target is a class or not. Explicit ones never rank. Conversions [do not chain](https://cql.hl7.org/03-developersguide.html#implicit-conversions), with each other or with System's.
- A value for a Choice that only declared conversions fit takes the alternative with the best rank. Two that are equally good are `model/ambiguous-conversion`, and a `convert` chooses one.
- A conversion also applies to the subtypes of its source, and of the declared ones, the one from the nearest type is used. Its target has to be exactly the type that is needed, where the order of the elements of a `Tuple` does not matter.
- Two conversions between the same types by different functions are `model/ambiguous-conversion`, whether implicit or explicit: at the second declaration, at the Library's own if an included Library has the other, and at the later `include` for two included Libraries. Its own example repeats a conversion that FHIR's Model Info has, so two by one function are one conversion, and it is implicit if either is.
- A conversion between types that System converts, even if only by `convert`, is `model/ambiguous-conversion` too, as it could not be told from System's. One from a type to itself or a supertype, or between a choice and what it is cast to, or one that a used Model Info has for a supertype of the source, is `type/conversion-redundant`, as it would never apply.
- The types may be any type specifier, such as `List<Dose>`, an `Interval`, a `Tuple` or a `Choice`. The grammar has no `System.Interval<...>`, though the change summary uses it. Write `Interval<...>`.
- It does not say how to choose from functions of one name. Elmforge takes the one for exactly the source type, else resolves a call without any conversion. `fluent` and `external` functions work.
- The grammar allows any function name, but a System function, such as `ToString`, belongs to no Library that `functionName` could name. It is `unsupported`, as is a namespace-qualified Library name. Define a function that calls it.
- A conversion is a call of a Library's function, so it cannot be in a parameter default, a `bind` value or a parameter constraint. The Diagnostic there names the function. A value that a function returns is not converted to its `returns` type, as with System's conversions.

## Source Narrative

By default, each declaration includes an `Annotation` carrying its Source Narrative (`Annotation.s`): nested text chunks mapped to ELM node `localId`s so tools can highlight measure logic. Chunk boundaries and `localId`s follow Elmforge's syntax tree and differ from the Reference Translator by design ([ADR 0004](docs/adr/0004-one-semantic-profile-superset-metadata.md)).

Disable it with `--no-narrative` (or `Options::narrative = false`), or drop `localId` references with `--no-local-ids`. On the Measure Corpus, Source Narrative adds ~11% to ELM JSON size and ~1% to in-process compile time.

## Layout

- `crates/elmforge`: pure compiler core (no filesystem or network I/O; supports `wasm32-unknown-unknown`).
- `crates/elmforge-elm`: standalone ELM wire types (supports `wasm32-unknown-unknown`).
- `crates/elmforge-cli`: the `elmforge` CLI.
- `crates/elmforge-harness`: dev-only verification harness (`publish = false`).

## Development

```sh
tools/check.sh          # CI gates, including the wasm32 build
node tools/spec/lookup.ts "function resolution"
node tools/e2e/run.ts   # run Elmforge's ELM on the Reference Translator's engine (ADR 0006)
node tools/e2e/run.ts --cql-2   # report runtime matches for cases introduced in 2.0
tools/bench/run.sh      # run Elmforge and cross-translator benchmarks
```

Rust builds need only Cargo and Rust. Spec lookup, e2e runs, and benchmarks require Node.js 24+ and access to pinned upstream sources on a fresh checkout (see [spec/README.md](spec/README.md)).

## License

Licensed under the [MIT License](LICENSE). Bundled and derived third-party files keep their own licenses; see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
