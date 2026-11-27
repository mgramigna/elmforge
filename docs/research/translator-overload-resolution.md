# How the Reference Translator resolves overloads and implicit conversions

Research for [#3](https://github.com/mgramigna/elmforge/issues/3) (child of map #1), feeding [Type system and overload resolution design](https://github.com/mgramigna/elmforge/issues/16). Date: 2026-11-27.

**Question.** How does the Reference Translator v5.7.0 resolve operator and function invocations, and how does each step show up in the emitted ELM? This covers candidate collection, conversion scoring, ambiguity, generics, choice types, `Any`, and `null`. It also covers where the System operator catalog lives, which nodes resolution inserts into ELM, and where the translator departs from the CQL 1.5.3 rules.

## Summary

- **Resolution is a two-tier score, not a count of conversions.** Each candidate's score is the sum of per-operand conversion scores: Exact 0, Subtype 1, Compatible 2, Cast 3, simple conversion 4, class conversion 5, interval promotion 6, list demotion 7, interval demotion 8, list promotion 9. Nested conversions add up. Ties are broken by summed type-category precedence (Simple 1 … Choice 6). If a tie remains, the call is an error when `mustResolve` is set and returns null otherwise. The 1.5.3 spec says "fewest required conversions".
- **The System catalog is a hard-coded Kotlin table.** `SystemLibraryHelper.load` registers about 2,900 lines of `Operator` and `GenericOperator` entries, plus ten implicit conversions, into an `OperatorMap`. That map is keyed by name, then by a subtype tree of signatures. Each `LibraryBuilder` builds a fresh copy.
- **Generic instantiations are cached by mutating the operator table.** This is the mechanism behind the order-dependence. Every instantiation of `T` is added as a concrete signature. Later calls then (a) try cached sub-signatures before the supertype match, and (b) count cached signatures as "overloads" when deciding whether to emit `signature`. So the same expression can produce different ELM, and even a different result type, depending on earlier definitions. Confirmed for #1856, #1137, `First`, and `Coalesce(null, 1)`, whose result type flips between `Any` and `Integer`.
- **`T` binds from the first operand.** Later operands are accepted if they are subtypes, compatible (`Any`), or implicitly convertible. When `null` (`Any`) comes first, `T` becomes `Any` and nothing is cast. When it comes second, it gets `As`. This explains the operand-order asymmetry in #1856 and #1137.
- **The untyped `null` is `System.Any`, and `Any` is "compatible" with every type.** Each `null` matched to a concrete parameter becomes `As(null, T)` (score 2). `null + null` and `null = null` are reported as ambiguous. `Length(null)` picks `Length(String)` over `Length(List<Any>)` only through the type-precedence tie-break.
- **Choice handling has two confirmed gaps.** When a choice member equals the parameter, the translator emits a plain, unconditional `As` and ignores subtype-compatible overloads (#1872, reproduced with System types). Calls with choice-typed arguments are expanded into per-member signatures before generic instantiation, so `Equal<H: choice>` is never instantiated and `choice = choice` is reported as ambiguous.
- **Resolution inserts `As`, `To*` FunctionRefs-as-operators, `ToList`, `SingletonFrom`, `If`/`Interval` (interval promotion), `PointFrom`, and `Query` (list conversion).** These inserted nodes never carry `resultTypeName` or `resultTypeSpecifier`, even with `EnableResultTypes`, because only parse-tree-tracked nodes and `Null` are decorated. The `To*` conversion nodes get their own `signature` under the signature-level rules.
- **The option profile changes acceptance, not only shape.** `Count(5)`, `5 in 5`, `Abs({1})`, and `{1} + 1` fail under npm `defaultOptions()` (promotion and demotion off). Under CLI defaults they compile to `ToList` or `SingletonFrom`. `before`, `after`, `same or before`, and `same or after` force `allowPromotionAndDemotion = true`, which overrides the options. Signature level `Overloads` emits `signature` based on mutable overload counts. `All` and `Differing` are deterministic.
- **Other departures from 1.5.3.** There is no `Long`→`Quantity` conversion of any kind, although the spec lists it as implicit. A local function shadows a better-matching System operator. Class↔tuple compatibility requires exact tuple equality, where the spec allows a subset. `v5.8.0` changes ELM for colliding overloads (#1889).

## Sources and method

- Translator source: `cqframework/clinical_quality_language` at `6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8` (v5.7.0, pinned in `references.toml`). Paths below are repo-relative. `CQL2ELM` = `cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm`. `MODEL` = `cql/src/commonMain/kotlin/org/hl7/cql/model`. Line numbers are at that rev.
- Behaviour checks: `@cqframework/cql@5.7.0` (npm), run under Node 24 with the System model info only. The harness and cases are in [`translator-overload-resolution/`](translator-overload-resolution/) (`run.ts`, `cases/*.cql`). It runs two profiles. "npm" is `defaultOptions()`: annotations, locators, `DisableListPromotion`/`DisableListDemotion`, signature level `Overloads`. "cli" is no options and signature level `None`. `rt` adds `EnableResultTypes`. All ELM quoted below comes from these runs, with `localId`, `locator`, and `annotation` stripped.
- Spec: CQL 1.5.3 text from the HL7 `v1.5.3` tag (`9c8135ad`), `input/pages/03-developersguide.md`. Sections: [Function Resolution](https://cql.hl7.org/N1/03-developersguide.html#function-resolution) (l.572), [Choice Types](https://cql.hl7.org/N1/03-developersguide.html#choice-types) (l.762), [Type Inference](https://cql.hl7.org/N1/03-developersguide.html#type-inference) (l.806), [Implicit Conversions](https://cql.hl7.org/N1/03-developersguide.html#implicit-conversions) (l.944, Table 3-J), [Implicit Casting](https://cql.hl7.org/N1/03-developersguide.html#implicit-casting) (l.1019), [Promotion and Demotion](https://cql.hl7.org/N1/03-developersguide.html#promotion-and-demotion) (l.1035), and [Conversion Precedence](https://cql.hl7.org/N1/03-developersguide.html#conversion-precedence) (l.1049). The text of these sections is unchanged in 2.0 (`spec/v2.0.0/sections/03-developersguide/types/conversion-precedence.md`, `.../libraries/function-resolution.md`). ELM 1.5.3 XSD: `.cache/spec-src/elm-1.5.3/schema/expression.xsd`.

## 1. Where the operator catalog lives

- **System library.** `CQL2ELM/model/SystemLibraryHelper.kt:17` (`load`) builds a `CompiledLibrary` named `System` v1.0 by calling `add(system, tb, Operator(...))` or `GenericOperator(...)` per signature. It is grouped by comment headers: Logical l.21, Nullological l.56, Conversion l.127, Comparison l.409, Arithmetic l.903, Date/Time l.1414, Interval l.1806, List l.2183, Aggregate l.2470, and Clinical around l.2680. Each operator gets a synthesized `FunctionDef` with operands `param1..n` (l.2947–2968).
- **Generic signatures.** These are `GenericOperator(name, Signature(...), resultType, TypeParameter("T"))` entries. Examples: `Overlaps<T>(interval<T>, interval<T>)` l.2008, `Union<T>(list<T>, list<T>)` l.2451, `SingletonFrom<T>(list<T>)` l.2404, `Coalesce<T>` with 1–5 arities l.60–125. `Equal` and `Equivalent` are concrete per System type, plus three constrained generics: `C: class`, `R: tuple`, and `H: choice` (l.416–423). The `T: value` and `(Any, Any)` forms are commented out (l.410–427). Type-parameter constraints are in `MODEL/TypeParameter.kt:27-58` (`canBind`). The `VALUE` constraint rejects `Any`.
- **Implicit conversions** are `Conversion.OperatorConversion(op, isImplicit = true)` registered in the conversion map:
  - `Integer→Long` l.241
  - `Integer→Decimal` l.262
  - `Long→Decimal` l.265
  - `Date→DateTime` l.286
  - `Integer→Quantity` l.336
  - `Decimal→Quantity` l.340
  - `Code→Concept` l.2684
  - `ValueSet→List<Code>` (ExpandValueSet) l.2889

  All other `To*` operators are registered with `isImplicit = false`, meaning explicit `convert` only. Model info can add more conversions (`LibraryBuilder.kt:245-249`). System ones are loaded at `LibraryBuilder.kt:464-475`.
- **Structure.** `CompiledLibrary.operatorMap` (`model/CompiledLibrary.kt:25`) is an `OperatorMap`: name → `OperatorEntry` (`model/OperatorMap.kt:5-20`). An `OperatorEntry` holds `SignatureNodes`, a tree where a node whose signature is a supertype of another becomes its parent (`model/OperatorEntry.kt:220-245`). It also holds a `genericOperators` map keyed by generic signature (l.9, 295-301).
- **Lifetime.** A fresh System `CompiledLibrary` is built per `LibraryBuilder`, i.e. per translated library (`LibraryBuilder.kt:464-468`). So the instantiation cache described in §4 is per library and starts empty for each one.

## 2. Candidate collection and the resolution walk

Entry point: `LibraryBuilder.resolveInvocation` (`LibraryBuilder.kt:1430`). It builds a `CallContext` from the operands' `resultType`s (l.1403-1428). It then calls `resolveCall(callContext)` (l.1541):

1. With no library qualifier, the local `compiledLibrary` is searched first (l.1544). Only if that returns null is `System` searched (l.1546). Other included libraries are searched only for fluent calls (l.1547-1557). **The first library that resolves wins. There is no cross-library ranking.** Check: with `define function "Abs"(x Decimal)`, `Abs(1)` binds to the local function through `ToDecimal`, not to System `Abs(Integer)` (case `shadow.cql`, S1).
2. With a qualifier, only that library is searched (l.1576).

Inside one library, `OperatorEntry.resolve` (`OperatorEntry.kt:350-376`) works in two steps:

- **Generic instantiation.** Choice-typed operands are first expanded into the Cartesian product of their members (`expandChoices`, l.309-330). Every `GenericOperator` is instantiated against each expanded signature (`GenericOperator.instantiate`, `model/GenericOperator.kt:37-64`). **Every successful instantiation is added to the entry as a concrete `SignatureNode`** (l.370-371).
- **Signature walk.** `SignatureNodes.resolve` (l.248-276) visits every top-level node. For each node, `SignatureNode.resolve` (l.75-136) does the following, in order:
  1. Exact match against the "invocation signature". This is the call signature with each top-level `Any` argument replaced by the operator's parameter type (l.22-46). If it matches, return.
  2. Otherwise, recurse into **sub-signatures** (l.102-103).
  3. Only if no sub-signature produced a result, try a subtype match on this node (l.105-121).
  4. Otherwise, try a conversion path (`requireConversions = true`, l.123-134).

  In every branch the per-operand conversions are computed by `Signature.isConvertibleTo` (`model/Signature.kt:35-69`). An operand that is a subtype needs no conversion. Anything else needs `ConversionMap.findConversion` to succeed.

Scoring and ranking happen in `OperatorMap.resolveOperator` (`OperatorMap.kt:49-126`):

- `score = Σ getConversionScore(callOperand, paramType, conversion)` (l.60-70). `getConversionScore` (`ConversionMap.kt:405-421`) returns 0 if the types are equal, 1 if the parameter is a supertype, and 2 if the call type `isCompatibleWith` the parameter. Otherwise it returns `conversion.score`.
- Lowest score wins. If several candidates tie, a second tier sums `getTypePrecedenceScore` over the *declared* parameter types: Simple 1, Tuple 2, Class 3, Interval 4, List 5, Choice 6, Other 7 (`ConversionMap.kt:12-20, 393-403`; `OperatorMap.kt:85-104`).
- A remaining tie throws "Call to operator X(...) is ambiguous with: …" when `mustResolve` is set (l.106-120). Otherwise the result is null.
- The error is caught upstream and the expression is emitted as a bare `{"type":"Null"}` (observed for `null + null`, `h(1)`, `g(choice)`).

`Includes`, `IncludedIn`, and their proper variants resolve both the interval/list operator and the point operator (`Contains`/`In`) with `mustResolve = false`. They keep the lower score, then the lower type score, and otherwise raise an error (`LibraryBuilder.kt:1145-1181`, used at l.1183-1330). Check: `Interval[1,5] includes 3` emits `Contains`. The spec's own example, `Interval[1, null] properly includes null`, emits `ProperContains` with `As Integer` on the `null`, as the spec requires.

### Conversion scores (`ConversionMap.kt:23-35`, `model/Conversion.kt`)

| Kind | Score | ELM produced (`LibraryBuilder.convertExpression`, l.2037-2115) |
| --- | --- | --- |
| Exact / Subtype / Compatible | 0 / 1 / 2 | none (Compatible gets a `Cast`, see below) |
| `Cast` (compatible type, e.g. `Any`→T, choice member) | 3 | `As` with `asType`/`asTypeSpecifier` (l.2039-2051). Choice→superset choice: no node |
| `OperatorConversion` to a simple type / class type | 4 / 5 (`Conversion.kt:22-25`) | the conversion operator node (`ToDecimal`, `ToLong`, `ToQuantity`, `ToDateTime`, `ToConcept`, `ExpandValueSet`) produced by `SystemFunctionResolver` (l.2092-2113) |
| `ChoiceNarrowingCast` / `ChoiceWideningCast` | 3 + inner | `As` to the member, then the inner conversion. If there are alternatives: `Case` of `Is`/`As` branches, `else Null` (l.2052-2087) |
| `ListConversion` | 4 or 5 + element | `Query` over alias `X` returning the converted `AliasRef` (l.1752-1783) |
| `IntervalConversion` | 4 or 5 + point | literal intervals are folded bound-by-bound (l.1945-1960). Otherwise `Interval` built from `Property low/high/lowClosed/highClosed` (l.1882-1935) |
| `IntervalPromotion` | 6 + inner | `If(IsNull(x), Null as Interval<T>, Interval[x, x])` (l.1865-1880) |
| `ListDemotion` | 7 + inner | `SingletonFrom` plus warning "List-valued expression was demoted to a singleton." (l.1794-1809) |
| `IntervalDemotion` | 8 + inner | `PointFrom` plus warning (l.1834-1849) |
| `ListPromotion` | 9 + inner | `ToList` (l.1811-1832). Boolean promotion warns |

`findConversion` (`ConversionMap.kt:310-389`) tries these in order and stops at the first hit:
1. `findCompatibleConversion`, i.e. `isCompatibleWith` → `Cast` (l.93-99).
2. Registered implicit conversions on the type or its supertypes (`internalFindConversion`, l.270-306). Two equally scored conversions raise "Ambiguous implicit conversion".
3. A `when` that tries list demotion, list promotion, interval demotion, interval promotion, choice-source, choice-target, list↔list, and interval↔interval, in that order (l.333-387).

Promotion and demotion apply only when `allowPromotionAndDemotion` is set for the call or the matching `ConversionMap` flag is on. The defaults are list on and interval off (l.38-41). `DisableListPromotion`/`DisableListDemotion` and `EnableIntervalPromotion`/`EnableIntervalDemotion` flip these flags (`LibraryBuilder.kt:121-140`). Nested conversions inside list, interval, or promotion wrappers are searched with `allowPromotionAndDemotion = false`, so only the global flags apply there (l.132-245).

## 3. Generics, `Any`, `null`, and choice types

**Binding `T`.** See `InstantiationContextImpl.isInstantiable` (`model/InstantiationContextImpl.kt:28-140`):
- The first operand that reaches an unbound `T` binds it, if `canBind` allows (l.31-37).
- For a later operand, the call is accepted if `bound ⊒ call` or `call` is compatible with `bound` (l.39-41).
- If `call ⊒ bound` or `bound` is compatible with `call`, `T` is rebound to `call` (l.42-50).
- Otherwise the code looks for an implicit conversion `call→bound` and accepts it (l.53-80), or a conversion `bound→call` and rebinds (l.83-102). Both adjust `conversionScore`, which is computed but not used by `OperatorMap` ranking.
- Container types recurse into this logic: `ListType.isInstantiable`, `IntervalType.isInstantiable`, and `SimpleType.isInstantiable` (`MODEL/ListType.kt:23-40`, `IntervalType.kt:23-40`, `SimpleType.kt:44-56`). They ask the context for conversion targets, including list or interval promotion and demotion when enabled (`InstantiationContextImpl.kt:155-311`). An instantiation that yields more than one target throws "Ambiguous generic instantiation".

Because `Any` is a supertype of everything and every type is compatible with `Any`, a leading `null` binds `T := Any` and swallows the rest without casts. A trailing `null` is compatible with the already-bound `T` and later gets a `Cast`:

```
null in {1, 2}        -> In(Null, List)              signature []   (T = Any, no cast)
1 + null / null + 1   -> Add(Integer,Integer) with As(Null, Integer) on the null side
Coalesce(1, null)     -> Coalesce(Integer,Integer), As on the null    (T = Integer)
Coalesce(null, 1)     -> Coalesce(Any,Any), resultTypeName Any        (when first in the library)
```

**`null`.** `visitNullLiteral` types it as `System.Any` (`Cql2ElmVisitor.kt:1032-1036`). `SimpleType.isCompatibleWith` makes `Any` compatible with every type (`MODEL/SimpleType.kt:38-41`), so `Any` scores 2 against any concrete parameter and is converted by `Cast` → `As`. `getInvocationSignature` also treats a top-level `Any` argument as an exact match for each candidate (`OperatorEntry.kt:22-46`). With no other operand to separate candidates, all candidates tie:
- `null + null` is ambiguous between `Add(Integer|Long|Decimal|String)`. `Add(Quantity, Quantity)` was dropped by type precedence, Class 3 > Simple 1.
- `null = null` and `Abs(null)` are also ambiguous.
- `Length(null)` resolves to `Length(String)` and not `Length(List<Any>)`, by type precedence (case `null.cql`).

The spec's [Implicit Casting](https://cql.hl7.org/N1/03-developersguide.html#implicit-casting) requires `As` for `5 * null`, and the translator does this. The spec is silent on `null` reaching a generic `T`.

**Choice types.** Sorting and flattening happen in the constructor (`MODEL/ChoiceType.kt:88-95`). Choice→X conversion first tries `isCompatibleWith`. That is true if *any member equals* X (`ChoiceType.kt:33-43`, through `BaseDataType.isCompatibleWith`, `MODEL/BaseDataType.kt:52-59`). The result is a plain `Cast` → unconditional `As`. The member-wise `ChoiceNarrowingCast` path (`ConversionMap.kt:101-115`, 355-361) is only reached when no member is equal. Members that are mere subtypes of X never match through `Cast`.

Reproduction with System types only (`choice.cql`): `f(Vocabulary)` and `f(Integer)` are both defined, and `Ch : Choice<Integer, ValueSet>`. Then `f(Ch)` emits `FunctionRef f` with `signature [Integer]` and `As(Ch, Integer)`, with no warning. A ValueSet value becomes `null` at runtime. This is #1872.

`g(Integer)` with `g(String)` gives an ambiguity error for `g(Choice<Integer,String>)`: both are Cast, score 3. `Ch2 + 1` → `Add(Integer, Integer)` with `As Integer`. `Length(Ch2)` → `Length(String)` with `As String`.

Because `expandChoices` replaces each choice with its members *before* generic instantiation, `Equal<H: choice>(H, H)` can never be instantiated for a choice-typed call (`OperatorEntry.kt:309-330, 359-374`). As a result `Ch2 = Ch2` fails with "ambiguous with Equal(Integer,Integer), Equal(String,String)".

**List union typing (`normalizeListTypes`, `LibraryBuilder.kt:865-924`).** If neither list type is a supertype of, or compatible with, the other, both operands are wrapped in `As List<Choice<...>>` before `Union`, `Intersect`, or `Except` is resolved. A `List<Any>` operand is a supertype, so it skips this step and falls into the first-operand `T` binding. That produces #1137's asymmetry: `{1,2,3} union ToList('s')` casts the right side through a `Query`/`As Integer` list conversion, and the reversed order does not.

## 4. The order-dependence mechanism (#1856, #1137, and more)

The cause is that `OperatorEntry.resolve` permanently adds each generic instantiation to the entry's signature tree (`OperatorEntry.kt:370-371`). That tree has two order-sensitive behaviours.

1. **Sub-signatures are tried before the parent's subtype match** (`OperatorEntry.kt:102-121`). Take `Interval[null,null] overlaps Interval[1,10]`:
   - Alone, it instantiates `Overlaps(Interval<Any>, Interval<Any>)` (`T` bound from the left `Any`). The right operand is a subtype, so there are no casts.
   - `Interval[1,10] overlaps Interval[null,null]` then instantiates `(Interval<Integer>, Interval<Integer>)`. `SignatureNodes.add` files it *under* the `Any` node (l.220-245).
   - On the next identical `Interval[null,null] overlaps Interval[1,10]`, resolution descends into that cached sub-node. The sub-node accepts the call through an `IntervalConversion` with `Cast`. The result is `As Integer` on both nulls and a different signature.
2. **`operatorHasOverloads` counts the cached signatures.** It is set when the entry has more than one same-arity top-level node, and a node with children counts twice (`OperatorEntry.kt:255-273`). Under `SignatureLevel.Overloads`, `signature` is emitted only when that flag is set (`LibraryBuilder.kt:1470-1478`). So the first use of a single-generic operator gets no signature, and later uses do.

Observed (npm profile, `first.cql`, `ivlnull.cql`, `coal.cql`, `union2.cql`):

```
define A: First({1})        -> First  signature []
define B: First({'a'})      -> First  signature [List<String>]
define C: First({1})        -> First  signature [List<Integer>]    # same CQL as A

NullOverlapsInteger1/2      -> signature [], no casts
IntegerOverlapsNull1        -> signature [Interval<Integer> x2], As Integer on right nulls
NullOverlapsInteger3        -> signature [Interval<Integer> x2], As Integer on left nulls

C2alone: Coalesce(null, 1)  -> resultTypeName Any,     signature []
C1:      Coalesce(1, null)
C2after: Coalesce(null, 1)  -> resultTypeName Integer, signature [Integer, Integer], As on null
```

The `Coalesce` case shows the cache can change a definition's **static result type**, not only the ELM shape. That can in turn change downstream overload choices. In 5.7.0 the #1137 union keeps its cast in both orders when the `List<Any>` side is on the right. The context dependence now shows only in `signature`, which differs from the older behaviour reported in the issue.

Under `SignatureLevel.All` or `None`, signature emission is deterministic. Branch (1) still makes casts, the chosen overload, and result types context-dependent for any generic operator reached with `Any` or convertible operands.

## 5. What the translator writes into ELM

- **`signature`** is a list of `TypeSpecifier`s set from the *resolved declared* operand types (`LibraryBuilder.kt:1470-1478`). The levels are defined at l.40-58 and the default is `Overloads` (`CqlCompilerOptions.kt:37`):
  - `All`: always.
  - `Differing`: when the declared signature differs from the call signature.
  - `Overloads`: when `operatorHasOverloads` is set.
  - `None`: never.

  For non-System overloaded functions below the required level, the translator warns instead (l.1479-1497). ELM 1.5.3 allows `signature` on `OperatorExpression` (`expression.xsd:133-148`), `FunctionRef` (l.247-263), and `AggregateExpression` (l.3017-3038). Its documentation says that without a signature, runtime operand types should be used. Inserted `To*`/`SingletonFrom`/`PointFrom` nodes are resolved through `resolveCall`, so they get their own `signature` under the same rules: e.g. `ToDecimal signature [Integer]` under `Overloads`. `ToList` and `As` are built directly and only ever carry an empty `signature`.

  Example from `sig.cql`, with signature levels None / Differing / Overloads / All:
  - `1 + 2`: – / – / `[Integer,Integer]` / `[Integer,Integer]`
  - `1 + 2.5`: – / `[Decimal,Decimal]` / `[Decimal,Decimal]` / same
  - `First({1})`: – / – / – / `[List<Integer>]`
- **Empty arrays.** The JSON serializer emits `"signature": []` on every operator node without a signature. This includes `As`, `Date`, and `Interval` constructors (observed throughout). Normalization should treat an empty `signature` as equivalent to an absent one.
- **`resultTypeName` / `resultTypeSpecifier`** are set by `decorate` only on nodes tracked to a parse-tree context (`Cql2ElmVisitor.kt:4538-4549`, `preprocessor/CqlPreprocessorElmCommonVisitor.kt:555-565`). `buildNull` always sets them on `Null` (`LibraryBuilder.kt:1986-1994`). All are stripped unless `EnableResultTypes` is set (`CqlCompiler.kt:159-169`, `elm/ElmEdit.kt:34-38`). Nodes inserted by conversion (`As`, `ToDecimal`, `ToList`, the promotion `If`, and so on) carry none (check: `rt.cql`). The interval-promotion `If` has an internal `resultType` of `Boolean` (`LibraryBuilder.kt:1878`), which looks like a bug but is not serialized.
- **Interval promotion** appears as `If(IsNull(x)) then Null(Interval<T>) else Interval[x, x]`. It is used only where enabled or forced: `before`, `after`, `same or before`, `same or after` (`Cql2ElmVisitor.kt:1955, 1968, 2216-2263, 2356-2417`), and `convert` (l.1795).

## 6. How the option profile changes outcomes

| CQL | npm `defaultOptions()` (no list promo/demo, `Overloads`) | CLI defaults (list promo/demo on, `None`) |
| --- | --- | --- |
| `Count(5)` | error: could not resolve | `Count(ToList(5))` |
| `5 in 5` | error | `In(5, ToList(5))` |
| `Abs({1})`, `{1} + 1` | error | `SingletonFrom` plus demotion warning |
| `5 included in 5` | error | `In(5, ToList(5))` (point form wins) |
| `@2020-01-01 same or after Interval[...]` | interval promotion (forced) | same, no signature |
| `1 + 2.5` | `Add` + `ToDecimal`, both with `signature` | no `signature` anywhere |

With promotion enabled, more candidates become applicable. Because list promotion scores 9 and list demotion 7, enabling them can make a previously failing call resolve. It can also add competitors that tie and change which overload wins. `allowPromotionAndDemotion = true` at a call site enables *all four* promotion and demotion kinds regardless of the flags (`ConversionMap.kt:335-352`). Differential tests must therefore pin the exact option set, including signature level.

## 7. Differences from the CQL 1.5.3 rules

| Spec 1.5.3 | Translator 5.7.0 |
| --- | --- |
| "least converting … fewest required conversions; equal count → ambiguous" ([Function Resolution](https://cql.hl7.org/N1/03-developersguide.html#function-resolution)) | Weighted additive score (§2). A cheaper conversion beats a costlier one even when the number of conversions is equal or larger. Ties fall to the type-precedence tier before an error |
| Precedence list of 10 categories ([Conversion Precedence](https://cql.hl7.org/N1/03-developersguide.html#conversion-precedence)) | Same order and the same type-precedence list, but nested conversions add scores (e.g. promotion + inner conversion) |
| Table 3-J: `Long→Quantity` implicit, and `ToQuantity(Long)` exists | Neither exists (`SystemLibraryHelper.kt:320-345`) |
| A choice can be used where any member type is expected, with an implicit cast ([Choice Types](https://cql.hl7.org/N1/03-developersguide.html#choice-types)) | Only members *equal* to the parameter count. The cast is unconditional, and subtype members are ignored (#1872). `choice = choice` is ambiguous (`expandChoices`) |
| Class and tuple types are compatible if one's elements are a subset of the other's by name | `ClassType`↔`TupleType` is compatible only if the tuple types are exactly equal (`MODEL/ClassType.kt:274-286`, `TupleType.kt:30-34`) |
| Unqualified call → "locally defined function, or a CQL system function" | Local library first. Any local match wins over a better System match (§2) |
| Interval promotion only for `same or before` / `same or after`; interval demotion unused ([Promotion and Demotion](https://cql.hl7.org/N1/03-developersguide.html#promotion-and-demotion)) | Also forced for `before` / `after` (with or without offsets), and list promotion and demotion are forced there too |
| Resolution is a function of the call (implied) | Depends on earlier generic instantiations in the same library (§4) |
| Generic binding is unspecified | Binding is driven by the first operand, so operand order matters for `Any` and convertible operands (§3) |

The spec text is the same in the 2.0 publication. None of these points are resolved by 2.0 clarifications that I found.

## 8. Translator tests worth mining

`cql-to-elm/src/jvmTest/kotlin/org/cqframework/cql/cql2elm/` contains `GenericOverloadsTests.kt`, `SignatureOutputTests.kt`, `TestPointIntervalSignatures.kt`, `IncludedSignatureOutputTests.kt`, and `CMS146SignatureTest.kt`. They exercise signature levels and generic overloads and are candidate inputs for the Differential Test corpus. I have not reviewed them line by line.
