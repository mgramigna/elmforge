# CQL 1.5.3 name resolution and scoping rules

Research for [#8](https://github.com/mgramigna/elmforge/issues/8) (child of map #1), feeding [Type system and overload resolution design](https://github.com/mgramigna/elmforge/issues/16). Date: 2026-11-27.

**Question.** What are CQL 1.5.3's name resolution and scoping rules, and which ELM reference node does each case emit? This covers identifier resolution order, query scopes, library-qualified and model-qualified names, functions and fluent functions, ambiguity and shadowing (spec vs. Reference Translator), and the mapping to `AliasRef`, `QueryLetRef`, `IdentifierRef`, `OperandRef`, `ParameterRef`, `ExpressionRef`, `FunctionRef`, and `Property`. It also covers what forces resolution to be interleaved with type checking, the definition-order and cycle rules, and which cases a System-only walking skeleton needs.

## Summary

- **The spec says little about resolution order. The Reference Translator's order is the real contract.** The spec gives only three rules: unqualified names refer to local or system components, qualified names refer to an included library, and "newly introduced identifiers hide existing identifiers" (aliases, operands, `let`s). The translator uses a fixed order: sort-clause result element, implicit `$this` property, `$index`/`$total`, alias (all query levels, innermost first), `let` (all levels), operand, library-level declaration, implicit-context property.
- **A library has one flat namespace for declared names, and functions live apart from it.** The namespace holds usings, includes, code systems, value sets, codes, concepts, parameters, and expression defs. Any duplicate is an error ("Identifier X is already in use in this library"). Functions sit in an overload map, so `define F` and `define function F()` can coexist. Type names resolve against Model Info, not this namespace.
- **The translator puts aliases ahead of `let`s, so it breaks the spec's "newest hides" rule.** `({1}) X let X: 'let' return X` emits `AliasRef X`. An outer query's alias also beats an inner query's `let` of the same name. Hiding produces warnings, never errors. Duplicate aliases in one multi-source query are also only a warning, and the default tuple then gets two elements with the same name.
- **Expression defs can be referenced before they are declared. The translator compiles them on demand and rejects any cycle, including recursive functions.** A declared return type does not help: `F` calling `F` is an error ("circular reference").
- **Resolution cannot be a pure pre-pass before type checking.** Several cases need types: sort-clause names resolve against the query's *result element type*; implicit `$this` and implicit-context names need `resolveProperty` on a type; `a.b` becomes either a qualified library reference or a `Property`, depending on what `a` resolved to; fluent and method calls need the receiver's type, and they fall back to *included* libraries; unqualified calls try the local library before System, chosen by signature match.
- **Sort is a special scope.** Aliases and `let`s are removed from scope in the sort clause. A bare name that resolves to a property of the result element becomes `IdentifierRef`, emitted as `ByColumn{path}`. Any other expression becomes `ByExpression`, which may contain `IdentifierRef` leaves. `sort by X.a` is rejected, which matches the spec ("alias references are neither required nor allowed").
- **`$index` and `$total` are spec'd but broken in translator 5.7.0, so there is no oracle for them.** Every use I tried gives "Internal translator error". `$this` works only inside FHIRPath-style method scopes and sort clauses, not as an alias of an ordinary query.
- **A System-only skeleton needs most of the machinery but no Model Info.** That covers expression, parameter, operand, alias, `let`, and aggregate references, tuple `Property`, and local and System functions. These need Model Info: implicit-context properties, model types, retrieves, the context `Patient` ExpressionDef, and `Search` nodes.
- **CQL 2.0 adds resolution-relevant changes.** It adds model aliases (`using … called X`), qualified model names, and new soft keywords (`type`, `path`, `label`, `identifier`, …). The new soft keywords stay usable in reference positions but can no longer name definitions unquoted. Fluent functions are already trial-use in 1.5.3, and the translator gates them on `compatibilityLevel >= 1.5`.

## Sources and method

- Spec text: HL7 CQL source at tag `v1.5.3` (commit `9c8135ad96571ecd1a79da2b4dc30a361d007d96`), `input/pages/*.md`. The grammar is `input/images/cql/cql.g4` plus `fhirpath.g4`. Links below are `https://github.com/HL7/cql/blob/v1.5.3/<path>#L<n>`. The 2.0 publication (`spec/v2.0.0/…` in the repo) was used only to compare.
- Translator: `cqframework/clinical_quality_language` @ `6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8` (v5.7.0), under `cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/`. Below, `LB` = `LibraryBuilder.kt`, `V` = `Cql2ElmVisitor.kt`, `CL` = `model/CompiledLibrary.kt`, `QC` = `model/QueryContext.kt`, `SMR` = `SystemMethodResolver.kt`. Full link prefix: `https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/`.
- Observed behavior: npm `@cqframework/cql@5.7.0` under Node. The harness and cases are in [`cql-name-resolution/`](cql-name-resolution/) (throwaway; paths are hard-coded to `/tmp`). Default `CqlCompilerOptions` were used (EnableAnnotations, EnableLocators, DisableListDemotion, DisableListPromotion; compatibility level 1.5; signature level Overloads). System Model Info came from `cql/src/commonMain/resources/org/hl7/elm/r1/system-modelinfo.xml` and FHIR 4.0.1 Model Info from `examples/js/cql2elm-nodejs/models/` at the pinned rev. In the outputs below, `localId`, `locator`, `annotation`, and `resultType*` are stripped, and integer literals are shown as bare numbers.

## 1. What the 1.5.3 spec says

- **Identifier Resolution** ([03-developersguide.md#L545-L570](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L545-L570)): an unqualified identifier "must refer to a locally or system defined component". A qualified one must name an included library's local identifier, and that library must contain the name. Forward declarations are allowed for named expressions "so long as the resolution does not result in a circular definition". Hiding: "newly introduced identifiers hide existing identifiers … query aliases, operand names, and let aliases are allowed to be defined with the same name as an existing identifier".
- **Function Resolution** ([L572-L579](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L572-L579)): an unqualified call must be a local function or a CQL system function. The least-converting signature wins, and a tie is an ambiguity error. A qualified call searches only that library. Forward declarations are allowed for functions, but not cycles.
- **Libraries** ([L485-L537](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L485-L537)): a library's local identifier must be unqualified and unique. References are not transitive. **Access modifiers** ([L539-L543](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L539-L543)): private components are not visible to other libraries.
- **Case sensitivity** ([L474-L483](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L474-L483)) and **identifiers** ([L365-L428](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L365-L428)): identifiers are case-sensitive, and names that differ only in case "should be avoided".
- **ELM uniqueness**: ExpressionDef names "must be unique within the artifact", and so must function names ([04-logicalspecification.md#L667-L705](https://github.com/HL7/cql/blob/v1.5.3/input/pages/04-logicalspecification.md#L667-L705)). Overloads are allowed in practice (§5).
- **Query scopes**:
  - `let` definitions have "access to all the available components of the query scope" and may use earlier `let`s ([03-developersguide.md#L1260-L1295](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L1260-L1295)).
  - Elements of a related (`with`/`without`) source "can only be accessed within the suchThat condition" ([04-logicalspecification.md#L831-L840](https://github.com/HL7/cql/blob/v1.5.3/input/pages/04-logicalspecification.md#L831-L840)).
  - The aggregate result alias "can be used within the aggregation expression" ([03-developersguide.md#L1491-L1543](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L1491-L1543)).
- **Sort** ([02-authorsguide.md#L533-L581](https://github.com/HL7/cql/blob/v1.5.3/input/pages/02-authorsguide.md#L533-L581)): sortable properties "are determined by the result type of the query … alias references are neither required nor allowed in the sort" (L563). `$this` and `$index` are usable in sort expressions (L581). ELM `ByExpression` repeats this ([04-logicalspecification.md#L785-L795](https://github.com/HL7/cql/blob/v1.5.3/input/pages/04-logicalspecification.md#L785-L795)).
- **IdentifierRef** ([04-logicalspecification.md#L797-L807](https://github.com/HL7/cql/blob/v1.5.3/input/pages/04-logicalspecification.md#L797-L807)): a reference that is "either unresolved, or has been resolved to an attribute in an unambiguous iteration scope such as Sort".
- **Property** ([04-logicalspecification.md#L92-L114](https://github.com/HL7/cql/blob/v1.5.3/input/pages/04-logicalspecification.md#L92-L114)): has `source` or `scope`. A scope names an AliasedQuerySource, LetClause, AggregateClause, SortClause, or a scoping operator. **Iteration** and **Total** ([L3157-L3185](https://github.com/HL7/cql/blob/v1.5.3/input/pages/04-logicalspecification.md#L3157-L3185)) model `$index` and `$total`.
- **Context**: `context Patient` "effectively … defines an expression named Patient" ([02-authorsguide.md#L269](https://github.com/HL7/cql/blob/v1.5.3/input/pages/02-authorsguide.md#L269)).
- **Fluent functions** are "a new feature of CQL 1.5, and are trial-use". With dot-invocation, the receiver becomes the first argument ([03-developersguide.md#L1598-L1659](https://github.com/HL7/cql/blob/v1.5.3/input/pages/03-developersguide.md#L1598-L1659)). Disabling method invocation also disables fluent functions ([06-translationsemantics.md#L412-L417](https://github.com/HL7/cql/blob/v1.5.3/input/pages/06-translationsemantics.md#L412-L417)). FHIRPath method calls are rewritten as queries over `$this` ([16-i-fhirpathtranslation.md#L1-L12](https://github.com/HL7/cql/blob/v1.5.3/input/pages/16-i-fhirpathtranslation.md#L1-L12)).
- **Semantic validation** must "maintain a stack of symbols that track the types of the objects currently in scope" ([05-languagesemantics.md#L390](https://github.com/HL7/cql/blob/v1.5.3/input/pages/05-languagesemantics.md#L390)). Table 5-C gives the node types (AliasRef = element type of the source; QueryLetRef = type of the let expression).
- **Grammar** ([cql.g4](https://github.com/HL7/cql/blob/v1.5.3/input/images/cql/cql.g4)):
  - `library: libraryDefinition? definition* statement*` (L24-L30). All usings, includes, terminology, and parameters come before any `define` or `context`.
  - Definition names (`expressionDefinition`, `alias` L195, `letClauseItem` L251, `aggregateClause` L263) use `identifier` (L932). Reference positions (`invocation`, `qualifiedIdentifierExpression` L288, `operandDefinition` L173) use `referentialIdentifier` = `identifier | keywordIdentifier` (L917, L705). So keywords such as `code`, `date`, and `context` can be referenced but not declared unquoted. Function names may be `functionIdentifier` keywords.
  - `invocation` includes `$this | $index | $total` (L436-L442).
  - `sortByItem: expressionTerm sortDirection?` (L280).

The spec does **not** define a precedence among aliases, `let`s, operands, and library-level names beyond "newest hides". It is also silent on duplicate aliases in one scope, on sort-scope resolution beyond the prose above, and on cross-library fluent lookup.

## 2. What the Reference Translator enforces

### 2.1 Unqualified identifier order

`LB.resolveIdentifier` ([LB#L2558-L2725](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L2558-L2725)). The comment block at the top lists a different order from the code; the code is authoritative. It checks:

0. In a type-specifier context, the identifier is returned as a literal for type resolution (L2571-L2573).
1. **Sort-clause result element** (`resolveQueryResultElement`, [LB#L3378-L3396](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3378-L3396)). This applies only in the sort clause of a plural query. `$this` becomes `IdentifierRef{$this}`. A property of `resultElementType` becomes `IdentifierRef{name}`.
2. **Implicit `$this` property** (`resolveQueryThisElement`, [LB#L3412-L3432](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3412-L3432)). This applies only in implicit queries created by FHIRPath methods (`SMR.enterQueryContext`, [SMR#L45-L56](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/SystemMethodResolver.kt#L45-L56)). The result is `Property{scope:"$this", path}`.
3. `$index` becomes `Iteration` and `$total` becomes `Total` (L2589-L2600). The visitor never reaches this code (§2.6).
4. **Alias**: searches every query on the stack, innermost first ([LB#L3398-L3409](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3398-L3409)). The result is `AliasRef`, typed as the element type of the source.
5. **Let**: searches every query, innermost first ([LB#L3434-L3445](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3434-L3445)). The result is `QueryLetRef`.
6. **Operand** of the innermost function being compiled ([LB#L3447-L3459](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3447-L3459)). The result is `OperandRef`.
7. **Library namespace**, exact match (`CL.resolve`, [CL#L117-L127](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/CompiledLibrary.kt#L117-L127)). The result is `ExpressionRef`, `ParameterRef`, `ValueSetRef` (with `preserve=true` at ≥1.5), `CodeSystemRef`, `CodeRef`, `ConceptRef`, or an internal `LibraryRef` for an include. There is no precedence among these kinds, because names in the namespace are unique.
8. **Implicit context property**: only if the current context has a *ParameterDef* with the same name as the context ([LB#L2739-L2759](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L2739-L2759)). The result is `Property{source: ParameterRef, path}`.
9. Otherwise the error is "Could not resolve identifier X in the current library". A case-insensitive near-miss changes the message to "Consider whether the identifier Foo (differing only in case) was intended" ([model/ResolvedIdentifierContext.kt#L41-L50](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/ResolvedIdentifierContext.kt#L41-L50)).

The visitor wraps this in its own `resolveIdentifier` ([V#L4083-L4118](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L4083-L4118)). If the name has not been compiled yet, it looks the name up in the preprocessor's `LibraryInfo` (expression or parameter), compiles that definition **on demand**, then resolves again with `mustResolve=true`.

Observed:
- **Implicit-context property needs a ParameterDef, not the context ExpressionDef.** In `using FHIR version '4.0.1' context Patient define G: gender`, the reference fails with "Could not resolve identifier gender". `Patient.gender` gives `Property{path:"gender", source: ExpressionRef Patient}`. So for FHIR/QDM, CQL does not resolve bare property names against the context. That path is only for the FHIRPath-style "context named like a parameter" case.
- **Case-insensitive near-miss**: `define Foo: 1 define Bar: foo` gives the error "Could not resolve identifier foo. Consider whether the identifier Foo (differing only in case) was intended."

### 2.2 Namespace, duplicates, and hiding warnings

- `CL.checkNamespace` ([CL#L29-L36](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/CompiledLibrary.kt#L29-L36)) rejects any second use of a name across usings, includes, code systems, value sets, codes, concepts, parameters, and expression defs. Function defs go into the `operatorMap` instead ([CL#L77-L86](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/CompiledLibrary.kt#L73-L103)). The visitor also catches duplicate expression defs that the preprocessor's map would otherwise hide ([V#L594-L612](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L594-L612)).
- Hiding is **warning-only**. `LB.pushIdentifier` ([LB#L3520-L3555](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3520-L3555)) warns "<kind> identifier X is hiding another identifier of the same name" whenever a new name matches a global or local one. Function overloads are exempt. Callers push aliases ([V#L3433-L3438](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L3433-L3438)), `let`s (L3456-L3461), operands ([V#L4414-L4419](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L4414-L4419)), and definitions (L152-L401, L563). String literals that equal an identifier also produce a warning (L622).

Observed (`e7.cql`):
```cql
library E7
parameter X Integer
define X: 1
define Foo: 1
define Bar: foo
define S: 'Foo'
```
```
[warning] 3:8 An expression identifier X is hiding another identifier of the same name.
[error]   3:1 Identifier X is already in use in this library.
[error]   5:13 Could not resolve identifier foo. Consider whether the identifier Foo (differing only in case) was intended.
[warning] 6:11 String literal 'Foo' matches the identifier Foo. Consider whether the identifier was intended instead.
```
`define F: 1` plus `define function F(): 2` gives only a warning. `F()` emits `FunctionRef F` and `F` emits `ExpressionRef F`.

### 2.3 Shadowing: spec principle vs. translator (divergence)

`a5.cql`:
```cql
define LetVsAlias: ({1}) X let X: 'let' return X
define NestedAlias: ({1}) X return (({'inner'}) X return X)
define InnerLetVsOuterAlias: ({1}) X return (({2}) Y let X: 'let' return X)
define function F(X Integer): ({'alias'}) X return X
define function G(Y Integer): ({1}) X let Y: 'let' return Y
```
| Def | Emitted reference | Matches "newest hides"? |
|---|---|---|
| LetVsAlias | `AliasRef X` (Integer), with the warning "A let identifier X is hiding…" | **No.** The `let` is newer, but the alias wins. |
| NestedAlias | inner `AliasRef X` | Yes |
| InnerLetVsOuterAlias | `AliasRef X` (the **outer** alias) | **No.** The inner `let` is newer. |
| F (operand vs alias) | `AliasRef X` | Yes |
| G (operand vs let) | `QueryLetRef Y` | Yes |

The cause is the order in §2.1: steps 4 and 5 scan all query levels for aliases before any level for `let`s. The emitted `AliasRef X` inside the inner query names a source the inner query does not declare. It is valid ELM only because engines look aliases up through enclosing scopes.

Other observed cases:
- `from ({1}) A, ({'s'}) A` gives only a warning. The implied return tuple then has two `A` elements ([QC#L14-L32](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/QueryContext.kt#L14-L32) stores sources in a `HashMap` and overwrites). This looks like a translator bug.
- `define S: {1,2}` plus `define SourceShadow: S S where S > 1` gives source `ExpressionRef S` and where `AliasRef S`. The source is resolved before the alias exists.

### 2.4 Query clause scopes

From `V.visitQuery` ([V#L3422-L3575](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L3422-L3575)) and the clause visitors (L3830-L3997):

| Clause | In scope | Observed |
|---|---|---|
| Source expressions | Outer queries' aliases and `let`s, operands, library names. **Not** sibling sources of the same query: sources are added only after all are visited (L3428-L3434). | `from ({1}) A, ({A}) B` gives the error "Could not resolve identifier A" |
| `let` items | All primary aliases, plus earlier `let`s. Each item is added as it is visited ([V#L3838-L3846](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L3838-L3846)). | `let a: X + 1, b: a + 1` gives `QueryLetRef a`. `let a: b, b: 1` gives the error "Could not resolve identifier b". |
| `with`/`without` source | Primary aliases and `let`s (the related alias is not added yet) | `with ({X}) Y such that X = Y` gives `AliasRef X` inside the With source |
| `such that` | Primary aliases, `let`s, and the related alias, which is removed afterwards ([V#L3857-L3885](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L3857-L3885)) | `… with ({2}) Y such that X = Y where Y = 2` gives the error "Could not resolve identifier Y" in the where clause |
| `where`, `return` | Primary aliases and `let`s | `AliasRef`, `QueryLetRef` |
| `aggregate R [starting e]: body` | The starting expression sees aliases and `let`s. `R` is registered as a synthetic `LetClause` ([V#L3920-L3956](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L3920-L3956)). | `({1,2,3}) N aggregate R starting 0: R + N` gives `Add(QueryLetRef R, AliasRef N)`. No `LetClause` is emitted, so engines must bind `QueryLetRef` to the AggregateClause identifier. Without `starting`, the accumulator is typed `Any` until the body is typed. |
| `sort` | Aliases and `let`s are **removed** before sort (L3504-L3505). Names resolve against the *result element type* (§2.1 step 1). Outer and library names still resolve. | see below |
| Nested queries | The inner query pushes a new `QueryContext`. All outer aliases and `let`s remain visible. | `({1,2}) X return (({3}) Y return X + Y)` gives `AliasRef X` and `AliasRef Y` |

Sort (`b1.cql`, with `T: {Tuple{a:2,b:'x'}, Tuple{a:1,b:'y'}}` and `D: 5`), via [V#L3968-L3997](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L3968-L3997):
```
T X sort by a                         -> {"type":"ByColumn","direction":"asc","path":"a"}
T X sort by a desc, b                 -> ByColumn a desc, ByColumn b asc
T X return Tuple{c: X.a} sort by c    -> ByColumn c   (resolved against the return type)
T X sort by Abs(a)                    -> ByExpression{Abs(IdentifierRef a)}
({3,1,2}) X sort by $this             -> ByColumn path "$this"
({3,1,2}) X sort desc                 -> ByDirection desc
T X sort by D                         -> ByExpression{ExpressionRef D}
T X sort by X.a                       -> error: Could not resolve identifier X
T X let k: 1 sort by k                -> error: Could not resolve identifier k
({3,1}) X sort by X                   -> error: Could not resolve identifier X
```
A sort item becomes `ByColumn` exactly when the parsed term is a bare `IdentifierRef`. A sort clause on a singular query is rejected ("Sort clause cannot be used in a singular query"), and so is one on an aggregate query.

### 2.5 Qualified names, properties, libraries

`a.b.c` (`qualifiedIdentifierExpression`) and `expr.member` are resolved left to right. `V.resolveQualifiedIdentifier` and `resolveMemberIdentifier` ([V#L4056-L4081](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L4056-L4081)) call `LB.resolveAccessor` ([LB#L3210-L3376](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3210-L3376)). What the member becomes depends on what the left side resolved to:

- Left is a `LibraryRef`: look the member up in that library's namespace. The result is `ExpressionRef`, `ParameterRef`, `ValueSetRef`, `CodeSystemRef`, `CodeRef`, or `ConceptRef`, each with `libraryName` set to the *local alias*. Private members are rejected ([LB#L1607-L1621](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L1607-L1621)).
- Left is an `AliasRef`: `Property{scope: alias, path}`.
- Left is list-typed and list traversal is on (the default): an implicit `$this` query, `Query(source $this, where path not null, return Property{source: AliasRef $this})`, flattened when the property is itself a list.
- Anything else: `Property{source: left, path}`. Chained members nest `Property` nodes; they are not merged into dotted paths.
- A bare library alias used as a value is rejected ([V#L1751-L1757](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L1751-L1757)).
- Property lookup goes through `resolveProperty(type, name)` ([LB#L2443-L2555](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L2443-L2555)). It walks base types, and it may return `Search` or apply a Model Info target map. **It needs the left side's type.**

Observed (`d1.cql`, `e1.cql`; `Lib` included `called L`):
```
L.X            -> {"type":"ExpressionRef","name":"X","libraryName":"L"}
L.P            -> {"type":"ParameterRef","name":"P","libraryName":"L"}
L.Twice(2)     -> {"type":"FunctionRef","name":"Twice","libraryName":"L","operand":[2]}
L.Hidden       -> error: Identifier Hidden in library L is marked private and cannot be referenced from another library.
Twice(2)       -> error: Could not resolve call to operator Twice with signature (System.Integer).   (unqualified, function lives in L)
L              -> error: Identifier L is a library and cannot be used as an expression.
Tuple{a: Tuple{b:1}}.a.b         -> Property b (source Property a (source Tuple))
T.a                              -> Property a (source ExpressionRef T)
({Tuple{a: Tuple{b:1}}}) X return X.a.b -> Property b (source Property{path a, scope X})
{Tuple{a:1}}.a                   -> Query($this … return Property a source AliasRef $this)
```

Model-qualified type names resolve through a separate path: `visitNamedTypeSpecifier` ([V#L422-L446](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L422-L446)) calls `LB.resolveTypeName` ([LB#L333-L393](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L333-L393)).
- The first qualifier names the model. Unqualified names try labels across all models, then the default model, then all models.
- The default model is the most recently loaded one ([LB#L212-L219](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L212-L219)).
- A name found in more than one model is an "ambiguous" error.
- Observed: `null as FHIR.Patient` and `null as Patient` both give `{http://hl7.org/fhir}Patient`. `5 is System.Integer` gives `{urn:hl7-org:elm-types:r1}Integer`.
- Type names never collide with the identifier namespace. `Patient` can be both the context ExpressionDef and a type.

### 2.6 `$this`, `$index`, `$total`

- `$this` binds only when an alias named `$this` exists. FHIRPath methods (`where`, `select`, `all`, list traversal, …) create that alias, and so does a sort clause (§2.4).
- Observed:
  - `{1,2,3}.where($this > 1)` gives `Query(source alias "$this", where Greater(AliasRef $this, 1))`.
  - `{Tuple{a:1}}.where(a > 0)` gives `Property{path a, scope "$this"}`.
  - `.select(a)` introduces `let $a` and `QueryLetRef $a`.
  - `({1}) X return $this` and a top-level `$this` both give the error "Could not resolve identifier $this".
- `$index` and `$total`: the translator has no `visitIndexInvocation` or `visitTotalInvocation` override. The default visitor returns a string, which crashes. Observed: `({3,1}) X sort by $index`, `{3,1}.where($index = 0)`, and `{1,2}.aggregate($total + $this, 0)` all give "Internal translator error." There is no oracle for these. The spec's intended nodes are `Iteration` and `Total` ([04-logicalspecification.md#L3157-L3185](https://github.com/HL7/cql/blob/v1.5.3/input/pages/04-logicalspecification.md#L3157-L3185)).

### 2.7 Functions, fluent functions, method invocation

- Unqualified call `f(args)` (`V.resolveFunctionOrQualifiedFunction`, [V#L4240-L4304](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L4240-L4304)):
  1. Inside an implicit `$this` scope, try method resolution on `$this`.
  2. In an implicit-parameter context, try method resolution on that parameter.
  3. Otherwise register every local overload with that name and resolve.
- `LB.resolveCall` ([LB#L1541-L1585](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L1541-L1585)) tries the **current library first, then System**. For fluent calls only, it then tries each included library in inclusion order, and the first hit wins. A local match therefore shadows System even when System has a better match. Observed: `define function Abs(i Integer): i` then `Abs(-1)` gives `FunctionRef Abs`, with no warning.
- System functions emit their own ELM node (`Add`, `Abs`, …) through `SystemFunctionResolver` (LB L1680-L1710). User functions emit `FunctionRef{name, libraryName?, operand[]}`. The `signature` element depends on `signatureLevel`.
- `expr.f(args)`, where `expr` is not a library (`SMR.resolveMethod`, [SMR#L271-L551](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/SystemMethodResolver.kt#L271-L551)): FHIRPath names (`where`, `abs`, `toString`, …) map to System operators. Any other name resolves as a fluent function, with the receiver as the first argument and `allowFluent=true` (L538-L548).
- `checkOperator` ([LB#L1594-L1605](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L1594-L1605)) enforces two rules: a fluent function needs fluent syntax, and fluent syntax needs a fluent function (or a System operator allowed as a method).
- Observed:
  - `3.dbl()` with a local fluent `dbl` gives `FunctionRef dbl`.
  - `2.triple()` with `triple` fluent in `L` and *no qualifier* gives `FunctionRef{name: triple, libraryName: L}`.
  - `dbl(3)` on a fluent function gives the error "…is a fluent function and can only be invoked with fluent syntax."
  - `3.dbl()` on a non-fluent function gives the error "…uses fluent syntax, but the operator is not defined as a fluent function."
  - With `compatibilityLevel=1.4`, both the definition and the call give the error "Feature Fluent functions was introduced in version 1.5…".
- Ordering among same-name local overloads uses the least-converting rule. That belongs to #16.

### 2.8 Definition order, forward references, cycles

- The grammar forces all `definition`s (using, include, terminology, parameter) before any `statement` ([cql.g4#L24-L30](https://github.com/HL7/cql/blob/v1.5.3/input/images/cql/cql.g4#L24-L30)).
- Expression defs, parameters, and functions can be referenced before they are declared. The preprocessor (`preprocessor/LibraryInfo.kt`: `resolveParameterReference` L82, `resolveExpressionReference` L137, `resolveFunctionReference` L156) indexes them, and the visitor compiles them on demand (§2.1, and [V#L4160-L4238](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/Cql2ElmVisitor.kt#L4160-L4238) for functions). The function header is registered first, and the body is compiled to learn the result type.
- Cycles are detected with a stack of expression or mangled-function names ([LB#L3637-L3643](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3637-L3643)).
- Observed:
  - `define A: B + 1  define B: 2` works. `B` is emitted **before** `A` in `statements.def`, so statement order follows compile order, not source order (relevant for differential normalization).
  - `define A: B  define B: A` gives the error "Cannot resolve reference to expression or function A because it results in a circular reference." It is followed by a cascading error, "Could not validate reference to expression B because its definition contains errors."
  - `define function F(n Integer) returns Integer: if n <= 0 then 0 else F(n - 1)` gives "Cannot resolve reference to expression or function F_{urn:hl7-org:elm-types:r1}Integer_ because it results in a circular reference." It also gives a spurious "operand identifier n is hiding…" warning and "Internal error: could not determine result type" at the caller. **Recursion is rejected even with a declared return type.**
- Parameter defaults must be compile-time evaluable (`checkLiteralContext`, [LB#L3729-L3733](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3729-L3733); spec: [02-authorsguide.md#L216](https://github.com/HL7/cql/blob/v1.5.3/input/pages/02-authorsguide.md#L216)). A reference to an expression, parameter, or function in a default is rejected.
- Expression references across contexts change the result type. A Patient-context def referenced from Unfiltered is promoted to `List<T>` ([LB#L3461-L3491](https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt#L3461-L3491)). So the type of an `ExpressionRef` depends on the referencing context.

## 3. Case → resolution rule → ELM node

| Case | Resolution rule (translator, §2) | ELM node | Needs types? | Needs Model Info? |
|---|---|---|---|---|
| Query source alias `X` | innermost query first, across all levels | `AliasRef{name}` | type = source element type | no |
| Related (`with`/`without`) alias | only inside its `such that` | `AliasRef` | | no |
| `let x` | all levels, after aliases; earlier lets only | `QueryLetRef{name}` | | no |
| Aggregate accumulator `R` | synthetic let | `QueryLetRef{name: R}` | starting or body type | no |
| Function operand | innermost function, after aliases and lets | `OperandRef{name}` | | no |
| Expression def | library namespace; on-demand compile; cycle = error | `ExpressionRef{name}` | result type, context promotion | no |
| Parameter | library namespace | `ParameterRef{name}` | | no |
| Code system / value set / code / concept | library namespace | `CodeSystemRef` / `ValueSetRef{preserve:true}` / `CodeRef` / `ConceptRef` | | no |
| `L.name` (include alias) | that library's namespace; private = error | the same `*Ref` with `libraryName: L` | | no |
| `L.f(args)` | that library's overloads | `FunctionRef{libraryName: L}` | yes (overloads) | no |
| `f(args)` unqualified | current library, then System | `FunctionRef` or a System operator node | yes | no |
| `x.f(args)` fluent | current library, System, then each include in order | `FunctionRef{libraryName?}` with the receiver as first operand | yes (receiver type) | no |
| `x.where(...)`, other FHIRPath methods | System method table | `Query` over alias `$this` | yes | no |
| `$this` in a method scope | implicit alias | `AliasRef{$this}`, or a bare property as `Property{scope:$this}` | yes | no |
| `alias.p` | property of the alias type | `Property{scope: alias, path}` | yes | for model types |
| `expr.p` | property of the expr type | `Property{source: expr, path}` (nested for chains), `Search`, or a list-traversal `Query` | yes | for model types |
| Sort `by name` | property of the result element type | `ByColumn{path}` (internally `IdentifierRef`) | yes | for model types |
| Sort `by expr` | aliases and lets out of scope; `IdentifierRef` for result properties | `ByExpression{…IdentifierRef…}` | yes | for model types |
| Sort `by $this` | result element | `ByColumn{path:"$this"}` | | no |
| `$index`, `$total` | spec: `Iteration` / `Total` | translator crashes | | no |
| Bare property in a context with a same-named ParameterDef | after all other steps | `Property{source: ParameterRef, path}` | yes | yes |
| `Patient` in `context Patient` | implicit ExpressionDef | `ExpressionRef{Patient}` | | yes |
| Type name `M.T` / `T` | model lookup, separate namespace | `NamedTypeSpecifier{name: QName}` | | System types: no; others: yes |

## 4. Resolution and type checking must be interleaved

Some resolution can happen before type checking: building scopes, binding aliases, `let`s, operands, and namespace names, detecting duplicates, and finding hiding and cycles. That part works on syntax alone. The following cases need types, so they cannot be decided in a type-free pre-pass:

1. **Sort clause**: a name means a property of the query's *result element type*, which is known only after the `return` expression is typed (§2.4).
2. **Member access `a.b`**: whether it is a library member, `Property` on an alias, `Property` on an expression, `Search`, or a list-traversal `Query` depends on what `a` resolved to and on its type (list or not; Model Info target maps).
3. **Implicit `$this` names in method scopes** and **implicit-context names** are tried as properties of a type before the lookup fails.
4. **Functions**: overload choice is by argument types. Fluent calls need the receiver type, and they may resolve into an *included* library with no qualifier. Local-before-System shadowing is decided per signature.
5. **ExpressionRef types** depend on the referencing context (Unfiltered promotes to a list). Forward references need the referenced def typed first, which is why the translator compiles on demand.
6. **Aggregate without `starting`**: the accumulator's type comes from the body.

One workable split: a syntactic binder resolves every unqualified simple name it can (alias, `let`, operand, namespace) and records the scope chain for the rest. Typing then resolves member access, sort names, implicit-scope names, and calls. On-demand typing of definitions (a query-based or memoized design) handles forward references and cycle detection.

## 5. Walking skeleton (System-only, no retrieve) vs. Model Info

- **System-only is enough for**:
  - the library namespace and duplicates;
  - `ExpressionRef`, `ParameterRef`, `OperandRef`, `AliasRef`, and `QueryLetRef` (including aggregate);
  - terminology refs (types are System);
  - tuple `Property` (source and scope forms);
  - list traversal over tuples;
  - sort with `ByColumn`/`ByExpression`/`ByDirection` over tuples;
  - FHIRPath methods over System types;
  - local, System, and included-library `FunctionRef`, and fluent functions;
  - cycle and forward-reference handling;
  - System type names.
  - Differential tests already pass for all of these with only `system-modelinfo.xml` loaded (the `a*`–`e7` cases above).
- **Needs Model Info**:
  - `using`/`context` and the context `Patient` ExpressionDef;
  - model type names and ambiguity across models;
  - properties of model classes, `Search`, and target maps;
  - choice-type property resolution;
  - implicit-context property resolution;
  - retrieves;
  - cross-context `ExpressionRef` promotion (this needs a non-Unfiltered context).

## 6. CQL 2.0 deltas that touch resolution

- `using` takes a `qualifiedIdentifier` and an optional `called localIdentifier` (2.0 `spec/v2.0.0/grammar/cql.g4`, `usingDefinition`; summary in `spec/v2.0.0/sections/v2.0-changelog/stu-changes-v2-0-0/change-summary.md` "Model Qualifiers" / "Model Aliases"). The first qualifier of a type name may now be a model *alias*, and model aliases join the library namespace.
- 2.0 `keywordIdentifier` adds `bind, conversion, explicit, extends, identifier, implicit, key, label, path, primary, related, retrievable, type` (diff of the 1.5.3 and 2.0 grammars). In 2.0 these are keywords. They are still allowed as `referentialIdentifier` (references, property names) but no longer as unquoted `identifier` in definitions, aliases, or `let`s. In 1.5.3 they are plain identifiers. The lexer must be version-gated, and the resolver can stay the same.
- New `define type/context/conversion` statements add model-level names (2.0 `03-developersguide/defining-models.md`, trial-use).
- FHIR-35916 adds a best practice that alias names should not be re-used in peer scopes (2.0 change-log L95). This is guidance, not a rule.
- The 2.0 Identifier Resolution text is unchanged from 1.5.3 (`spec/v2.0.0/sections/03-developersguide/libraries/identifier-resolution.md`).

## 7. Spec vs. translator divergences to decide (#11)

1. Alias beats `let` (same query, and outer alias vs. inner `let`), against the spec's "newest hides" (§2.3).
2. Duplicate aliases in one query are only a warning, and the output tuple has duplicate names (§2.3).
3. `$index` and `$total` crash the translator (§2.6). There is no oracle.
4. Recursive functions are rejected even with declared return types. This is consistent with the spec's "no cycles", but worth confirming as intended.
5. A local function shadows a System function of the same name with no diagnostic (§2.7).
6. Unqualified fluent calls resolve into included libraries, which the spec does not state. The spec says unqualified calls must be local or System (§1).
7. `statements.def` order follows compile order once forward references are involved (§2.8). Differential tests need to normalize this.
