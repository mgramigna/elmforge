# Known Reference Translator deviations from CQL 1.5.3

Research for [#10](https://github.com/mgramigna/elmforge/issues/10) (child of map #1), feeding the divergence-policy
grilling in [#11](https://github.com/mgramigna/elmforge/issues/11). Date: 2026-11-27.

**Question.** Where does Reference Translator v5.7.0 deviate from the CQL 1.5.3 spec or the Conformance Suite? How common
are the deviations, how serious are they, and where do they cluster?

## Summary

- **On the Conformance Suite, the translator is about 99% aligned.** It clearly contradicts the suite on **4 of 2,043
  tests (0.2%)**: `Ceiling`/`Floor` of `2147483648` and `-2147483649` are marked `invalid="semantic"`, but they
  translate cleanly. Counting every out-of-range literal test, it accepts **18 tests (0.9%)** whose CQL the suite calls
  invalid. The other 14 of those are marked `invalid="true"`, which a run-time error also satisfies. The translator
  rejects **no** valid 1.5-eligible test. Every one of its 23 errors on valid tests comes from 2.0 features or
  `versionTo="1.3"`.
- **Nearly all suite-visible deviations are one gap: the translator does almost no compile-time value checking.** It
  never range-checks Integer, Long, or Decimal literals. Its Date/DateTime literal checks allow month 00, day 00,
  hour 24, minute 60, and second 60. It accepts `@T24:00`. It accepts `minimum Boolean` and `width of` a DateTime
  interval. In each case the engine has to catch the problem, or it goes uncaught.
- **The serious deviations are not in the suite, because the suite is System-only.** Four open upstream bugs produce
  **semantically wrong ELM with no diagnostic**:
  - timing phrases with a precision ([#1955](https://github.com/cqframework/clinical_quality_language/issues/1955), affects CMS22);
  - overload resolution on choice types, bound with a silent `As` that yields null ([#1872](https://github.com/cqframework/clinical_quality_language/issues/1872));
  - a null `else` replaced by an Interval on QI-Core choice properties ([#1871](https://github.com/cqframework/clinical_quality_language/issues/1871), already in published CMS bundles);
  - order-dependent casts in `union` ([#1137](https://github.com/cqframework/clinical_quality_language/issues/1137)).

  One open bug **rejects valid CQL** in current CMS content: a choice of sibling profiles
  ([#1831](https://github.com/cqframework/clinical_quality_language/issues/1831)). All five involve Model Info, choice types, or
  phrase lowering. None can be reproduced System-only.
- **Some ELM depends on the order of definitions.** The same CQL gets different casts and `signature`s depending on what
  was resolved earlier in the library (#1856, observed in 5.7.0 output; #1137). A differential test cannot match this
  byte for byte without copying the translator's caching.
- **Shape deviations from the spec's CQL-to-ELM tables are few and harmless.** `!=` is emitted as `Not(Equal)`
  instead of `NotEqual`: 0 `NotEqual` nodes appear in the ELM for all 55 `!=` expressions in the suite. `Take(n)` becomes
  `Slice(0, Coalesce(n, 0))`. The minimum Integer `-2147483648` becomes `Negate(Literal "2147483648")`, a literal outside
  the Integer range that the reference engine special-cases.
- **Two behaviours in the ticket's premise turn out not to be spec deviations.**
  - **Unit validation.** The spec requires valid UCUM units, so validating them is compliant. The only deviation is that
    the translator's own `validateUnits` option is never read.
  - **`{"type":"Null"}` for failed defines.** This is error recovery the spec does not address at all.
- **Upstream would not notice these deviations.** The upstream engine tests run an **older bundled copy** of the suite,
  which lacks the newer `invalid="semantic"` cases. Their harness also logs and skips an "invalid" test that returns a
  result. **v5.8.0 shipped on 2026-11-25**, four days after 5.7.0, and changes emitted ELM for colliding function
  overloads ([#1889](https://github.com/cqframework/clinical_quality_language/pull/1889)).
- **Upstream tracking.** About 10 of the 92 open `bug`-labelled cqframework issues (~11%) are translator spec
  deviations. Most of the rest are engine run-time bugs. Seven more relevant reports carry no label.

## Sources and how each claim was checked

Every catalogue row has an **evidence** tag:

- **observed**: ELM or an error produced by `@cqframework/cql@5.7.0`, from Efficacy's suite run. See
  [Efficacy research, elm-for-conformance-suite.md](https://github.com/mgramigna/efficacy/blob/research/elm-for-conformance-suite/docs/research/elm-for-conformance-suite.md).
  I re-read that run's ELM output files (default options plus UCUM) rather than re-running the translator.
- **source**: read in the translator source at
  [`6ce7dfc`](https://github.com/cqframework/clinical_quality_language/tree/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8)
  (tag `v5.7.0`), but not executed.
- **reported**: an upstream issue report. Where I could not re-check it against 5.7.0, the row says so.

Path prefixes used below:

| Prefix | Means |
| --- | --- |
| `TR:` | `cqframework/clinical_quality_language@6ce7dfc` (v5.7.0), repo-relative |
| `C2E/` | `TR:cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/` |
| `SPEC:` | `HL7/cql@v1.5.3` (`9c8135a`), `input/pages/<file>:<line>`, e.g. `SPEC:09-b-cqlreference.md:212` → <https://github.com/HL7/cql/blob/v1.5.3/input/pages/09-b-cqlreference.md#L212> |
| `G153:` | 1.5.3 grammar, `HL7/cql@v1.5.3:input/images/cql/cql.g4` (the file `grammar.md` includes) |
| `SUITE:` | `cqframework/cql-tests@0a8f7d3`, `tests/cql/<file>:<line>` (local copy under `spec/tests/cql-tests/`) |
| `#n` | `cqframework/clinical_quality_language` issue or PR *n* |

The spec is paraphrased throughout (© HL7). Translator excerpts are short (Apache-2.0).

## Catalogue

Classes: **AI** accepts invalid CQL · **RV** rejects valid CQL · **WE** semantically wrong ELM · **DS** ELM shaped
differently from what the spec describes · **C** contested (spec, suite, and translator disagree among themselves).

Severity:

- **High**: silently changes run-time results, or blocks real content from compiling.
- **Medium**: accepts CQL the spec rules out, after which engines fail or diverge at run time. Also: ELM that depends on context or definition order.
- **Low**: shape only, or an error deferred from compile time to run time with the same eventual outcome.

### A. Literals and lexical values

| # | Case | Reproduction (CQL → translator 5.7.0) | Spec / suite | Class | Sev. | Status · evidence |
| --- | --- | --- | --- | --- | --- | --- |
| A1 | Integer literal out of range | `Ceiling(2147483648)` → `Ceiling(ToDecimal(Literal{valueType:Integer, value:"2147483648"}))`, no error. The same happens for `2147483648`, `+2147483649`, and so on. `createNumberLiteral` only checks whether the text contains a `.` (`C2E/LibraryBuilder.kt:2274-2284`). | Integer range is −2³¹..2³¹−1 (`SPEC:09-b-cqlreference.md:212`, `SPEC:03-developersguide.md:651`). The suite marks 4 cases `invalid="semantic"` (`SUITE:CqlArithmeticFunctionsTest.xml:150,172,302,324`) and 7 cases `invalid="true"` (`SUITE:ValueLiteralsAndSelectors.xml:113-145`, `SUITE:CqlTypesTest.xml:174-178`). | AI | Medium | Open: [#882](https://github.com/cqframework/clinical_quality_language/issues/882) (2022, about the engine's error message), [#1956](https://github.com/cqframework/clinical_quality_language/issues/1956) (Decimal/DateTime). Observed. |
| A2 | Long literal out of range | `9223372036854775808L` → `Literal{valueType:Long}` with no check (`C2E/LibraryBuilder.kt:2286-2294`) | Long range (`SPEC:09-b-cqlreference.md:197`). `SUITE:CqlTypesTest.xml:206` `invalid="true"` | AI | Medium | Not tracked separately. Source. |
| A3 | Decimal literal beyond scale 8 or magnitude 10²⁸ | `0.000000001` → `Literal{Decimal, "0.000000001"}`. `10000000000000000000000000000.00000000` → accepted verbatim | Precision 28, scale 8 (`SPEC:09-b-cqlreference.md:178`, `SPEC:03-developersguide.md:655`). 6 cases `invalid="true"` (`SUITE:ValueLiteralsAndSelectors.xml:321-371`). Upstream's own engine test skips the three `TenthStep` cases (`TR:engine-fhir/src/jvmTest/kotlin/org/hl7/fhirpath/CQLOperationsR4Test.kt:110-113`) | AI | Medium | Open: [#881](https://github.com/cqframework/clinical_quality_language/issues/881), [#1956](https://github.com/cqframework/clinical_quality_language/issues/1956). Observed. |
| A4 | Minimum Integer is emitted as an out-of-range literal | `-2147483648` → `Negate(Literal{Integer, "2147483648"})`. The reference engine has a matching special case (`TR:engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/elm/executing/NegateEvaluator.kt:61-72`). Its Long variant was buggy until [#1865](https://github.com/cqframework/clinical_quality_language/issues/1865). | The 1.5.3 grammar has no signed literals; polarity is a separate expression (`G153` `polarityExpressionTerm`). The spec maps unary minus to `Negate` (`SPEC:06-translationsemantics.md`, table 6-H). The suite expects `Ceiling(-2147483648)` = −2147483648 (`SUITE:CqlArithmeticFunctionsTest.xml:160`). | DS | Low (results) / High (fidelity) | By design. Observed. |
| A5 | Date/DateTime literal components not range-checked | Month is checked with `month in 0..12`, day with `0..maxDay`, hour with `0..24`, minute and second with `0..60` (`C2E/Cql2ElmVisitor.kt:910-946`). So `@2014-00-00`, `@2014-01-01T23:60:60`, and `@0000-01-01` are accepted. | Date @0001-01-01..@9999-12-31 and DateTime ..T23:59:59.999 (`SPEC:09-b-cqlreference.md:139,155`; `SPEC:03-developersguide.md:652-653`) | AI | Medium | Not tracked. #1956 asks for a DateTime range diagnostic. Source, not executed. |
| A6 | Time literal `@T24:00` accepted | `require(hour in 0..24)`. Minutes, seconds, and milliseconds are rejected only when greater than 0 at hour 24 (`C2E/Cql2ElmVisitor.kt:806-825`). `@T24:59:59.999` is rejected, as the suite expects (`SUITE:CqlTypesTest.xml:246`); `@T24:00:00.000` is accepted. | Time range @T00:00:00.0..@T23:59:59.999 (`SPEC:09-b-cqlreference.md:288`) | AI | Low | Not tracked. Source. |
| A7 | Extra fractional-second digits are silently truncated | `@T10:00:00.1239`: the regex captures `\d+`, then `padEnd(3,'0').substring(0,3)` keeps `123` (`C2E/Cql2ElmVisitor.kt:823`, `:950`) | Grammar allows any number of digits. The spec defines millisecond precision (`SPEC:09-b-cqlreference.md:35`) but does not say whether extra digits are an error, rounded, or truncated. | C | Low | Not tracked. Source. |

### B. Type checking and overload resolution

| # | Case | Reproduction | Spec / suite | Class | Sev. | Status · evidence |
| --- | --- | --- | --- | --- | --- | --- |
| B1 | `minimum`/`maximum` of an unsupported type | `minimum Boolean` → `MinValue{valueType: Boolean}`. `visitTypeExtentExpressionTerm` does no type check (`C2E/Cql2ElmVisitor.kt:1247-1258`). | The spec says invoking it on any other type is an error (`SPEC:09-b-cqlreference.md:2181,2226`). The suite uses `invalid="true"` (`SUITE:CqlArithmeticFunctionsTest.xml:542,578`), so run time is acceptable. | AI (deferred) | Low | Not tracked. Observed. |
| B2 | `width of` a Date/DateTime/Time interval | `width of Interval[DateTime(2012,1,5), DateTime(2012,1,25)]` → `Width` with signature `Interval<DateTime>`. `Width` is registered as generic `Width<T>(Interval<T>)` with no point-type constraint (`C2E/model/SystemLibraryHelper.kt:2174-2180`). | The spec says width is not defined for intervals of these types (`SPEC:09-b-cqlreference.md:4487-4497`). Suite: `invalid="true"` (`SUITE:CqlIntervalOperatorsTest.xml:2129-2137`) | AI (deferred) | Low | Open: [#734](https://github.com/cqframework/clinical_quality_language/issues/734) (`Interval<Any>`). Observed. |
| B3 | Ambiguous unqualified type names not reported | `using FHIR …` `using System …` `define function f(q Quantity): q` compiles. Resolution tries the "default model" first, which is whichever model was loaded **last** (`C2E/LibraryBuilder.kt:213-217`, `:339-360`). | If an unqualified name matches in more than one model, it is an ambiguity error, unless the System `using` is implicit (`SPEC:03-developersguide.md:600-625`) | AI | Medium | Open: [#1388](https://github.com/cqframework/clinical_quality_language/issues/1388). Source agrees with the report. |
| B4 | Overload resolution on a choice argument binds with an unconditional `As` | An argument of type `Choice<A,B>`, an overloaded function, and a parameter equal to one component: the call binds to that overload, and a `B` value casts to null. Root cause: `ConversionMap.findCompatibleConversion` and `ChoiceType.isCompatibleWith` (per the issue). | Least-converting resolution; a cast must be valid for the operand (`SPEC:03-developersguide.md:574`, `:774-790`) | WE | High | Open: [#1872](https://github.com/cqframework/clinical_quality_language/issues/1872) (2026-10). Reported, needs FHIR/QI-Core Model Info. |
| B5 | `else null as Interval<DateTime>` replaced by an Interval | On QI-Core 6.0.0, `if false then Interval[condition.abatement, @2000) else null as Interval<DateTime>` → an `If` with Interval selectors in both branches | Wrong ELM: changes the result from null to an interval with closed null bounds | WE | High | Open: [#1871](https://github.com/cqframework/clinical_quality_language/issues/1871), maintainer confirmed. Present in published CMS122/125/130/165/137 bundles (per the issue thread). Reported. |
| B6 | Function on a choice of sibling profiles rejected | On `USQualityCore`, `([ConditionProblemsHealthConcerns] union [ConditionEncounterDiagnosis]) C return C.pi()` with `pi(FHIR.Condition)` → "Could not resolve call…". Casting to the base type is also refused. | Each component is a subtype of the parameter (`SPEC:03-developersguide.md:774`) | RV | High | Open: [#1831](https://github.com/cqframework/clinical_quality_language/issues/1831), a regression since 5.2.0; 3.27.0 accepted it. Reported. |
| B7 | `Interval[null, null]` typing depends on operand side and definition order | Observed in 5.7.0 output for the suite: `Interval[1,10] ends Interval[null,null]` → `Ends(…, Interval(As[Integer](null), As[Integer](null)))`. But `Interval[null,null] overlaps Interval[1,10]` → `Overlaps(Interval(null,null), …)` with no casts and an empty `signature`. Per #1856, adding an unrelated earlier define changes the later ELM. | The spec doesn't spell this out. Overload instantiation should not depend on unrelated definitions. | DS | Medium | Open: [#1856](https://github.com/cqframework/clinical_quality_language/issues/1856). Observed (asymmetry) and reported (order dependence). Cases: `SUITE:CqlIntervalOperatorsTest.xml:541,1384`. |
| B8 | `union` casts depend on definition order | `ListOfIntegers union ToList('MyString')` casts the strings to Integer (null). With the reverse-order union defined earlier, it doesn't cast. | Same as B7. Changes results. | WE | Medium | Open since 2023: [#1137](https://github.com/cqframework/clinical_quality_language/issues/1137). The last comment (2023-10-27) still reproduces it. Not re-verified at 5.7.0. |
| B9 | `Coalesce` in an `aggregate` infers Any | `aggregate R: Coalesce(R, 1) * X` → `Multiply(As(Integer, Coalesce(…)), X)` | Shape only | DS | Low | Open: [#1862](https://github.com/cqframework/clinical_quality_language/issues/1862). Reported. |
| B10 | Duplicate function definitions accepted | Two identical `define fluent function name(practitioner Practitioner)` compile | Duplicate signatures make resolution ambiguous (`SPEC:03-developersguide.md:574`) | AI | Low → Medium | Open: [#1643](https://github.com/cqframework/clinical_quality_language/issues/1643). **Changed in v5.8.0** ([#1889](https://github.com/cqframework/clinical_quality_language/pull/1889)): overloads whose target-substituted signatures collide are collapsed if their bodies match and rejected if they differ. So 5.7.0 and 5.8.0 ELM differ. Reported. |
| B11 | Overloaded operators callable by function name; `Divide` not lowered | `Divide(1.0, 0.0)` → bare `FunctionRef{name:"Divide"}` with no `libraryName`, which the engine can't resolve. `Modulo(…)`, `TruncatedDivide(…)`, and `Negate(…)` are lowered to native nodes (`C2E/SystemFunctionResolver.kt:37-56`); `Add`/`Subtract`/`Multiply`/`Divide` fall through to a generic `FunctionRef` (`C2E/LibraryBuilder.kt:1663-1720`). | The spec doesn't define `Divide(…)` as CQL syntax; its CQL form is `/` (`SPEC:06-translationsemantics.md`, table 6-H) | AI + WE | Medium | Open: [#1953](https://github.com/cqframework/clinical_quality_language/issues/1953) (2026-11-24). Source agrees. |
| B12 | `using … called <alias>` | `using FHIR version '4.0.1' called FHIR` is accepted in 1.5 mode. `called Foo` is rejected: "Local identifiers for models must be the same as the name of the model" (`C2E/Cql2ElmVisitor.kt:136-141`). | `called` on `using` isn't in the 1.5.3 grammar (`G153:40-42`) but is in 2.0 (`spec/v2.0.0/grammar/cql.g4:48-50`) | AI (1.5) / RV (2.0) | Low | Open: [#611](https://github.com/cqframework/clinical_quality_language/issues/611) (2021). Source. |

### C. Translation semantics and ELM shape

| # | Case | Reproduction | Spec | Class | Sev. | Status · evidence |
| --- | --- | --- | --- | --- | --- | --- |
| C1 | Timing phrase with a precision lowered at millisecond granularity | `@2000-01-01T23:00:00.0 1 year or less before day of @2000-01-01T01:00:00.0` → `And(In[precision=Day](X, Interval[Y − 1 year, Y)), Not(IsNull(Y)))`. The open high bound only excludes 1 ms, so the result is `true`; it should be `false`. | "or less before" means within the interval ending just before Y, at the stated precision (`SPEC:02-authorsguide.md:1935-1941`; `SPEC:15-h-timeintervalcalculations.md:552-590`) | WE | High | Open: [#1955](https://github.com/cqframework/clinical_quality_language/issues/1955), reproduced on 5.7.0 and 5.8.0-SNAPSHOT by the reporter. Affects CMS22. Reported. |
| C2 | `!=` emitted as `Not(Equal)` | `null as String != null` → `Not(Equal(As…, As…))` (`C2E/Cql2ElmVisitor.kt:1659-1673`). Across the whole suite's ELM there are 0 `NotEqual` nodes for 55 `!=` expressions. | Tables 6-G, 6-K, and 6-L map `!=` to `NotEqual` (`SPEC:06-translationsemantics.md:155,268,310`). `!~` → `Not(Equivalent)` does match the spec. | DS | Low | Not tracked. Same result, since `Not(null)` = null. Observed. |
| C3 | `Take(n)` adds a `Coalesce` | `Take(L, n)` → `Slice(L, 0, Coalesce(n, 0))` (`C2E/SystemFunctionResolver.kt:501-515`) | Table 6-L gives `Slice(0, n)` (`SPEC:06-translationsemantics.md:317`). A null `n` must give an empty list (`SPEC:09-b-cqlreference.md:5098`), which `Coalesce` implements. | DS | Low | By design. Source. |
| C4 | Implicit conversions and `signature` emitted | `ToDecimal`, `As`, and `signature` are added throughout | Allowed: the spec says translators may emit implicit conversions explicitly (`SPEC:06-translationsemantics.md`, after table 6-E) | not a deviation | – | Listed because it shapes fidelity, not compliance. |
| C5 | `properly included in null` resolves to `ProperIn` | `{1,2,3,4,5} properly included in null` → `ProperIn` (null typed as `Interval<List<Integer>>`) since 3.22.0 | A list is not an ordered point type, so `Interval<List<T>>` is not a valid instantiation | WE / DS | Low | Open: [#1512](https://github.com/cqframework/clinical_quality_language/issues/1512). **Not reproduced** on the pinned suite: `{'s','u','n'} properly included in null` gives `ProperIncludedIn(List,List)` in 5.7.0. It may depend on element type. |

### D. Contested: the spec, suite, and translator disagree among themselves

| # | Case | What each says | Note |
| --- | --- | --- | --- |
| D1 | Are out-of-range literals a **compile-time** error? | The spec gives ranges only (`SPEC:09-b-cqlreference.md:178-212`). It also says arithmetic overflow yields null (`SPEC:04-logicalspecification.md:1422`), and **no** spec text says an out-of-range literal is a translation error. The suite says it is one (`invalid="semantic"` on 4 tests) but marks the same literal `invalid="true"` on 7 others. The translator accepts all 18. | A1 is stated firmly against the suite, but the spec itself is only implied. If Elmforge rejects these literals, it must still accept `-2147483648` (A4), so a check on the literal token alone is not enough. |
| D2 | Tuple `=`/`~` across differing tuple types | The suite expects a compile-time error with the translator's exact message (`SUITE:CqlComparisonOperatorsTest.xml:842-851`). The translator rejects these. The translator's **own** `@Ignore`d tests say `Tuple{Foo:null} != Tuple{Bar:null}` should compile and be `true`, with "TODO: fix once issue is resolved in translator" (`TR:cql-to-elm/src/jvmTest/kotlin/org/cqframework/cql/cql2elm/TranslationTests.kt:293-311`). The spec says equality is true only if the tuples are "of the same type" (`SPEC:09-b-cqlreference.md:1477,1554`), which implies a `false` result, not an error. | Elmforge matching the translator also matches the suite. |
| D3 | `null ~ null`, `null = null`, `null !~ null` | The translator reports ambiguous resolution (#435, "known issue", 2019). The suite now **ratifies** this: `null !~ null` is `invalid="semantic"` (`SUITE:CqlComparisonOperatorsTest.xml:1057`). | The suite's `invalid="semantic"` cases agree with the translator except for A1. |
| D4 | `DateTime + 30` | #1800 asks for a compile-time error. But 1.5.3 makes Integer→Quantity an implicit conversion (`SPEC:03-developersguide.md:953`), so `Add(DateTime, Quantity)` type-checks, and the run-time error from unit `'1'` follows from that. | **Not a deviation.** |
| D5 | Duplicate `include` of one library under two aliases | #1427 says this should be an error. The spec only requires aliases to be unique (`SPEC:03-developersguide.md:489`), and they are. | Not a deviation under the 1.5.3 text. |
| D6 | FHIRPath `'a' \| 'b'` | #1798: rejected as `Union(String, String)`. With list promotion disabled (the default options), rejecting it is consistent with CQL `union` over lists. | An options question, not a deviation. |

### E. Translator behaviour outside the spec (not deviations, but policy-relevant)

| # | Behaviour | Evidence | Why it matters |
| --- | --- | --- | --- |
| E1 | **Failed subtrees become `{"type":"Null"}`, and ELM is still emitted.** Every `visit` catches exceptions, records the error, and returns `of.createNull()` for the node that threw (`C2E/preprocessor/CqlPreprocessorElmCommonVisitor.kt:93-118`). Errors appear only as `CqlToElmError` annotations. | Source; observed by Efficacy | The spec defines no output for invalid libraries. Only the failing node is replaced, so a define can be partly emitted (e.g. `Add(1, Null)`). In Efficacy's suite run the failing node was the define root. |
| E2 | **Only the first root-cause error is recorded** unless `EnableDetailedErrors` is set (same lines, `isDetailedErrorsEnabled`). | Source | Relevant to multi-error diagnostics ([#18](https://github.com/mgramigna/elmforge/issues/18)). |
| E3 | **`validateUnits` is never read.** The field exists (`C2E/CqlCompilerOptions.kt:32`), but `createQuantity` always validates non-calendar units (`C2E/LibraryBuilder.kt:2321-2370`). | Source; observed by Efficacy | Unit validity is **required by the spec** (`SPEC:09-b-cqlreference.md:228`, `SPEC:04-logicalspecification.md:246`), so always validating is compliant. The deviation is from the translator's own documented option. |
| E4 | **No CQL language-version gate.** `compatibilityLevel` only separates 1.3 from 1.5 or later (`TR:...LibraryBuilder.isCompatibleWith`, per Efficacy). 2.0-only grammar such as `using … called` is parsed in any mode (B12). The 1.3-only `timezone` keyword is gated. | Grammar diff: `TR:grammar/cql.g4` vs `G153` | Elmforge's 1.5.3/2.0 gate has no translator behaviour to copy. |
| E5 | **Upstream does not run the current suite.** `engine-fhir` tests a bundled older copy, which lacks the Ceiling/Floor range, `NotEquivalentNullNull`, and `CoalesceMoreThanFiveArgs` cases. Their harness logs "marked as Invalid, but it got a result … Skipping." instead of failing (`TR:engine-fhir/src/jvmTest/kotlin/org/hl7/fhirpath/TestFhirPath.kt:163-170`). It also skips 40 Conformance Suite tests (`CQLOperationsR4Test.kt:72-243`, the `cql/` entries). | Source | Translator deviations against the current suite are invisible upstream. Expect them to persist. |

## Patterns and frequency

**Conformance Suite.** The pinned suite (`cql-tests@0a8f7d3`) has 2,055 `<test>` elements, 2,043 of which parse (some are
commented out). From Efficacy's run:

| Bucket | Tests | Share | Translator vs. suite |
| --- | ---: | ---: | --- |
| `invalid="semantic"`, translator rejects | 5 | 0.24% | agrees |
| `invalid="semantic"`, translator **accepts** (A1) | 4 | 0.20% | **contradicts** |
| `invalid="true"` out-of-range literal, translator accepts (A1–A3) | 14 | 0.69% | allowed (an engine error also passes), but against the suite's own semantic rule |
| `invalid="true"`, translator rejects at compile time | 3 | 0.15% | allowed |
| valid, translator errors, 2.0 or `versionTo 1.3` | 23 | 1.13% | outside 1.5.3 |
| valid 1.5-eligible, translator errors | **0** | 0% | – |
| `!=` emitted as `Not(Equal)` (C2) | 55 | 2.7% | shape only |

So, against the suite, deviations come down to **one category: literal range checking.**

**Issue tracker.** cqframework has 274 open issues, 92 of them labelled `bug` (337 `bug` issues are closed). The repo
also holds the engine, and most open bugs are engine run-time bugs (DateTime arithmetic, uncertainty, Quantity, string
functions, …). By my reading, 10 of the 92 are translator spec deviations: #1955, #1872, #1871, #1862, #1856, #1831,
#1388, #1137, #734, #611. Unlabelled translator reports include #1643, #1953, #1956, #882, #881, #1512, and #1427. The
only translator change released after 5.7.0 is #1889 (B10), in v5.8.0. None of the catalogued open issues is fixed
upstream yet.

**Where they cluster.**

1. **Literals and compile-time value checks** (A1–A6, B1, B2). These are frequent in the suite and mostly Medium. In
   every case the translator emits ELM whose value is outside its declared type, or defers the error to the engine.
   Being stricter here is cheap for Elmforge. Policy has to decide error, warning, or match, and the minimum-Integer
   rule (A4) has to be handled whatever is chosen.
2. **Choice types, profiles, and Model Info** (B3–B6). These are rare in the suite (zero, since it is System-only) but
   common in CMS/QI-Core content, and they are where the **High** severity sits. B4 and B5 change results silently. B6
   blocks compiling content the 3.x pipeline shipped.
3. **Order-dependent inference around null and Any** (B7, B8, B9). This affects reproducibility more than correctness.
   A byte-for-byte Differential Test of a define can fail because of an *earlier* define.
4. **Phrase lowering** (C1). It is High, and it sits in a construct that measures use heavily: timing phrases with a
   precision.
5. **Deliberate shape choices** (A4, C2, C3). They are harmless, cheap to match, and well understood.

**How serious, honestly.** For **System-only expressions**, the translator is close to spec-compliant: the gaps are
missing checks, not wrong answers. The cases that produce **wrong answers** need FHIR/QI-Core/QDM Model Info or timing
phrases, so the walking skeleton will not hit them. Efficacy consumes default-options ELM from these same measures, so
it is already running any wrong ELM from B5 (in published bundles) and C1.

## Open questions

1. **Out-of-range literals (A1–A3, D1).** Should Elmforge emit an error (agreeing with the suite), a warning plus the
   translator's literal (agreeing with ELM fidelity), or a strictness option? Whatever it does, `-2147483648` and
   `-9223372036854775808L` must stay valid. Does Elmforge fold them, or keep the translator's
   `Negate(Literal "2147483648")`, which Efficacy would then need to special-case as the Java engine does?
2. **Can `NotEqual` be emitted (C2)?** It is spec-correct, but it never appears in translator output, so Efficacy may
   never have been exercised on it. Matching `Not(Equal)` costs nothing.
3. **Order-dependent ELM (B7, B8).** The differential harness needs a normalization or allow-list rule. Elmforge should
   not copy the translator's resolution caching. Which form does the harness treat as canonical?
4. **Tuple equality across types (D2).** The suite and the translator agree; the translator's own TODO and the spec text
   do not. Should this go to HL7 (a Jira ticket) before Elmforge picks a side?
5. **Date/time literal leniency (A5, A6).** Is `T24:00` (ISO-8601 "end of day") accepted on purpose? The spec ranges
   exclude it.
6. **Translator pin.** v5.8.0 already changes ELM for colliding overloads (B10). Should the Differential Test pin stay
   at 5.7.0, or track releases? This is for #9/#17.
7. **High-severity model-dependent bugs (B4, B5, B6, C1).** If Elmforge produces spec-correct ELM here, it will
   *differ* from the CMS bundles Efficacy validates against. Does the divergence policy want a "known translator bug"
   list per case, with a test that asserts the spec-correct ELM?
8. **Multiple models without `default` semantics (B3).** The translator silently picks the last-loaded model. Elmforge
   will need its own rule, and the spec gives one: an ambiguity error.

## Method notes and limits

- I did not run the translator. "Observed" rows come from the ELM files of Efficacy's 5.7.0 run (Bun 1.4.3, default
  options plus a UCUM service, suite `0a8f7d3`), which I re-read. "Source" rows are code reading only. Some
  could behave differently at run time because of paths I didn't trace, especially A5, A6, A7, and B3.
- Issue reports were taken at face value unless marked otherwise. Several (B4, B5, B6) need Model Info that isn't
  available here.
- Spec lines refer to the HL7 `v1.5.3` tag. Where I used the 2.0 corpus (B12 grammar), the 1.5.3 text was checked too.

## Sources

- Reference Translator v5.7.0, `cqframework/clinical_quality_language@6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8`:
  - `cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/`: `LibraryBuilder.kt`, `Cql2ElmVisitor.kt`, `SystemFunctionResolver.kt`, `CqlCompilerOptions.kt`, `model/SystemLibraryHelper.kt`, `preprocessor/CqlPreprocessorElmCommonVisitor.kt`
  - `grammar/cql.g4`
  - `cql-to-elm/src/jvmTest/kotlin/org/cqframework/cql/cql2elm/TranslationTests.kt`, plus resources `TupleDifferentKeys.cql`, `UncertTuplesWithDiffNullFields.cql`, `NullIvlCollapse_NullCollapse.cql`
  - `engine-fhir/src/jvmTest/kotlin/org/hl7/fhirpath/{TestFhirPath,CQLOperationsR4Test}.kt`
  - `engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/elm/executing/NegateEvaluator.kt`
- v5.8.0 release notes: <https://github.com/cqframework/clinical_quality_language/releases/tag/v5.8.0> (published 2026-11-25).
- cqframework issues (state as of 2026-11-27), all open unless noted: #435, #611, #734, #881, #882, #1137, #1388, #1427,
  #1512, #1643, #1798, #1800, #1831, #1856, #1862, #1871, #1872, #1953, #1955, #1956; #1855 (closed 2026-11-23 by PR
  #1889); #1865 and #1849 (closed, engine).
- CQL 1.5.3, `HL7/cql@v1.5.3` (`9c8135ad96571ecd1a79da2b4dc30a361d007d96`): `input/pages/{02-authorsguide,
  03-developersguide, 04-logicalspecification, 06-translationsemantics, 09-b-cqlreference,
  15-h-timeintervalcalculations}.md`, `input/images/cql/cql.g4`.
- CQL 2.0 grammar (lookup aid only): `spec/v2.0.0/grammar/cql.g4`.
- Conformance Suite `cqframework/cql-tests@0a8f7d32809cd1b8f595b89e415bcfc855913b28`: `tests/cql/*.xml`.
- Efficacy, "Getting ELM for the conformance suite":
  <https://github.com/mgramigna/efficacy/blob/research/elm-for-conformance-suite/docs/research/elm-for-conformance-suite.md>.
