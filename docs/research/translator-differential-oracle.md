# Running the Reference Translator for Differential Tests

Research for [#9](https://github.com/mgramigna/elmforge/issues/9) (child of map #1), feeding [Differential Test and Conformance Suite harness](https://github.com/mgramigna/elmforge/issues/17). Date: 2026-11-27.

**Question.** How should Elmforge run the Reference Translator to produce Differential Test oracles, and can the same tooling execute Elmforge's ELM for end-to-end Conformance Suite runs? Specifically: per-Library option control, rejections and error annotations as data, wrapping Conformance Suite expressions into Libraries, Libraries with `include`s, all under Node 24; whether the npm package's engine can evaluate ELM JSON produced elsewhere; and whether generated oracles should be committed or cached when `cargo test` must need only Cargo.

## Summary

- **One small Node 24 module can drive the translator with no build step and full control of the options.** `@cqframework/cql@5.7.0` is plain ESM. It imports in 234–266 ms under Node v24.18.0. Each translation builds a fresh `LibraryManager` from a profile object that sets every field. No profile leaked into another when they were interleaved, and every run's `CqlToElmInfo` matched its profile. [E1, E2]
- **Treat a rejection as data from two channels: the translator API and the ELM annotations.** `translator.exceptions` lists every severity, whatever `errorLevel` says. `CqlToElmError` annotations follow `errorLevel`, so a warning appears at `Info` and `Warning` but not at `Error`. A failed define is still emitted, as `{"type":"Null"}`. A syntax error can swallow the next define completely. Errors need `EnableLocators` before they can be traced back to a define. [E3]
- **Wrapping many tests into one Library changes the oracle ELM for other tests.** With the npm default `SignatureLevel.Overloads`, 416 of 2,006 defines got different normalized ELM when wrapped one-per-file instead of one-per-Library. In 411 of those, only the presence of `signature` changed. With `All` or `None`, 11 still differ. Those include a different operator (`Includes` vs `Contains`) and, under the CLI profile, a flip between rejection and acceptance (`EquivTupleJohnJohnFalse{,2}`). So Differential Test oracles should use one test per Library. [E4]
- **Translating the suite is cheap.** Per-file wrapping took 5.9 s for 16 Libraries and 2,006 defines, about 3 ms per define. Per-test wrapping took 26.5 s for 2,006 Libraries, about 13 ms each. Output was byte-identical across runs and processes. The suite's ELM is 4.34 MB raw with `defaultOptions()+EnableResultTypes`, 2.49 MB after normalization, and 0.31 MB gzipped. [E4, E8]
- **Includes resolve from an in-memory map, but take the oracle for an included Library from a separate translation.** Errors inside an include come back tagged with that Library's `libraryId`. A missing include is reported as an `include` error. The copy compiled for an include has its statements re-sorted by name, unlike a direct translation. [E5]
- **The same npm package's engine can run ELM from elsewhere, if three conditions hold.** It evaluated stripped ELM with a patched literal (`1 + 40` → `41`). The ELM must be supplied through a JS `LibrarySourceProvider.getLibraryContent` with `enableCqlOnly=false`. It must carry a `CqlToElmInfo` whose version and option set match the engine's exactly. Every statement needs a result type; inner nodes don't. If any check fails, the engine silently falls back to CQL source and reports "Could not load source". On translator ELM it passed 1,911 of 2,015 live suite tests in 10.2 s. [E6]
- **`cql-execution@3.3.2` is the no-strings fallback.** It ran fully stripped, typeless, provenance-free ELM and passed 1,823 of 2,015 tests (33 s, with a cruder comparator). It has gaps (`ProperContains`, boundaries, uncertainty) and can't call include functions from `Unfiltered` context. [E7]
- **v5.8.0 makes no difference to System-only oracles.** All 16 suite Libraries were byte-identical apart from `translatorVersion`. Engine results matched failure for failure. The #1889 reconciler only matters when profile types share a Model Info `target`. Both versions already silently keep the first of two same-signature functions with different bodies. [E9]
- **Recommendation: commit the corpus and the normalized oracles, and regenerate them with a Node tool.** `cargo test` needs both the CQL input and the oracle on disk, and `spec/` is gitignored and built by Node. So commit the wrapped `.cql` Libraries (Apache-2.0, attributed) and normalized oracle JSON with provenance. A separate Node CI job regenerates them and fails on any diff. Keep the engine run out of `cargo test`. [E8]

## Setup and pins

- Node v24.18.0 (Linux). Scratch install in `/tmp/elmforge-exp/deps` (never in the repo) took 2.5 s: `@cqframework/cql@5.7.0`, `cql58@npm:@cqframework/cql@5.8.0`, `@lhncbc/ucum-lhc@8.0.1`, `fast-xml-parser@5.12.1`, `cql-execution@3.3.2`. `node_modules` is 55 MB, and each `@cqframework/cql` copy is 15 MB.
- `@cqframework/cql@5.7.0` has `gitHead` `6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8` (`npm view`). That is tag `v5.7.0` (`git ls-remote`) and the `references.toml` pin, so the source read below matches the artifact run. `@cqframework/cql@5.8.0` has `gitHead` `e31ffe807f4cf074f067eef031727e282b8677c8` = tag `v5.8.0`, published 2026-11-25T23:18Z. Its runtime deps are `saxes`, `@js-joda/core` and `@js-joda/timezone` only. Its exports include `./engine` beside `./cql-to-elm` (`npm view … exports`; [npm-cql/package.json]).
- `cql-execution@3.3.2` has `gitHead` `1991335e7ad490a8db88a05dd7f03dc3eecbda6d`, repo `cqframework/cql-execution` (`npm view`). I read only its installed `lib/` (not a source checkout), so cql-execution claims cite installed files.
- Conformance Suite: cqframework/cql-tests `0a8f7d32809cd1b8f595b89e415bcfc855913b28` (`tools/spec/sources.json`), read from the local `spec/tests/cql-tests/tests/cql/`. 2,043 tests were parsed. Gating for 1.5.3 removes 28: 27 with `version="2.0"` and 1 with `versionTo="1.3"`. That leaves 2,015 live tests: 1,977 `false`, 29 `true` and 9 `semantic`.
- cql-tests-runner `3698c3433bfd228d9a8966e71bef6b33dd0a75b4` is used only as a reference for loading and wrapping.

## E1. Running the translator in Node 24

The wrapper ([`oracle.mjs`](#oraclemjs)) wires the providers the way upstream's own JS consumers do. Upstream's playground registers model info and library source providers through `modelInfoLoader.registerModelInfoProvider` and `librarySourceLoader.registerProvider`, and builds a validate-only UCUM service from `@lhncbc/ucum-lhc` ([playground/cql/cql-to-elm.ts], [playground/cql/cql-engine.ts]). Two JS facts make this required rather than optional:

- **No provider discovery in JS.** `getLibrarySourceProviders` returns an empty iterator ([LibrarySourceProviderJs.kt]). The same holds for model info, so `SystemModelInfoProvider` must be registered by hand (Efficacy finding; [ModelInfoProviderJs.kt]).
- **No default UCUM service in JS.** `defaultLazyUcumService` throws "No default UCUM service available." ([UcumServiceJs.kt]). `createUcumService(convert, validate, multiply, divideBy)` builds one ([UcumService.kt] lines 117–150). The translator needs only `validate`. The engine also needs `convert`, `multiply` and `divideBy` for quantity arithmetic: it reads `libraryManager.ucumService` in `UnitConversionHelper.kt`, `MultiplyEvaluator.kt`, `ExpandEvaluator.kt` and `EvaluationVisitor.kt` ([engine runtime]).

Everything is plain `.mjs`, so Node 24 needs no flags. The spec tooling already runs `.ts` directly with `node tools/spec/lookup.ts` (repo `tools/spec/build.ts` header). A harness written as `tools/<x>/*.ts` would run the same way. The package's `.d.mts` files are generated by Kotlin's experimental TypeScript generator (npm README), so keep the translator behind one small module.

Measured import time for `cql-to-elm` + `cql` was 234–266 ms in sequential runs, and 300–630 ms when five processes ran at once.

## E2. Per-Library option control

**Profiles must set every field.** `new CqlCompilerOptions()` starts with an empty enum set but non-empty scalar defaults: `validateUnits=true`, `compatibilityLevel="1.5"`, `errorLevel=Info`, `signatureLevel=Overloads`, `enableCqlOnly=false` ([CqlCompilerOptions.kt] lines 31–40). `defaultOptions()` adds `EnableAnnotations`, `EnableLocators`, `DisableListDemotion` and `DisableListPromotion` (lines 309–318). The CLI builds its options from flags. It has `SignatureLevel.None` by default, and `validateUnits` is true only with `--validate-units` ([cql-to-elm-cli Main.kt] lines 237–242 and 352–375). `makeOptions(profile)` therefore writes `options`, `signatureLevel`, `compatibilityLevel`, `errorLevel`, `enableCqlOnly` and `validateUnits` explicitly.

**Options belong to the `LibraryManager`, and its compiled-library cache does too.** `LibraryManager(modelManager, cqlCompilerOptions, libraryCache, lazyUcumService, …)` holds `compiledLibraries` ([LibraryManager.kt] lines 28–46), and `resolveLibraries` serves includes from that cache when they are present (lines 116–178). So per-Library control means a fresh `LibraryManager` per translation, or at least per profile with the cache cleared. The upstream playground mutates one manager's option set and clears `compiledLibraries` before every run ([playground/cql/cql-engine.ts]). A fresh manager is simpler and costs nothing measurable: the per-test timing in E4 already includes it.

Measured ([`probe-options-errors-includes.mjs`](#probe-options-errors-includesmjs), part 1). I interleaved `npmDefault → cliDefault → npmDefault` on a Library using implicit list promotion (`F(1)` with `F(List<Integer>)`) and demotion (`1 + {2}`):

| Profile | Accepted | Errors | `CqlToElmInfo.translatorOptions` / `signatureLevel` |
| --- | --- | --- | --- |
| npmDefault | no | `Could not resolve call to operator F with signature (System.Integer)`; `… Add with signature (System.Integer, list<System.Integer>)` | `EnableAnnotations,EnableLocators,DisableListDemotion,DisableListPromotion` / `Overloads` |
| cliDefault | yes | – | `""` / `None` |
| npmDefault (again) | no | same two | same as first |

`CqlToElmInfo` records the enum options and signature level only. It doesn't record `compatibilityLevel`, `errorLevel`, `validateUnits` or `enableCqlOnly`. Keep the full profile next to each oracle (as the #2 findings already noted).

## E3. Rejections and error annotations as data

**The translator records errors and carries on; it doesn't throw.** Every visit catches the exception, records it and returns `Null` for the failing node ([CqlPreprocessorElmCommonVisitor.kt] lines 93–118, per the #10 findings). `LibraryBuilder.addException` always stores the exception. `shouldReport` filters only what goes into `library.annotation` ([LibraryBuilder.kt] lines 509–548). Measured:

- **Failed defines.** `"TypeErr": 1 + 'a'`, `"Partial": 2 + (3 + 'b')` and `"UnitErr": 5 'furlongs'` were each emitted as a whole-define `{"type":"Null"}` with `locator` and `localId`, but no `resultTypeName`. `"Good"` beside them translated normally.
- **Annotation shape.** `{"type":"CqlToElmError","libraryId":"Bad","libraryVersion":"1","startLine":3,"startChar":19,"endLine":3,"endChar":25,"message":"Could not resolve call to operator Add with signature (System.Integer, System.String).","errorType":"semantic","errorSeverity":"error"}`.
- **Detailed errors.** Without `EnableDetailedErrors` there were 3 errors. With it there were 4: the nested failure added "Could not determine signature for invocation of operator System.Add". The flag therefore changes the error list.
- **`errorLevel` filters annotations, not the API** ([`probe-warnings.mjs`](#probe-warningsmjs)). An alias that hides a define raises a warning ("An alias identifier A is hiding another identifier of the same name."). At `Info` and `Warning` both the warning and the error are annotated. At `Error` only the error is. `translator.exceptions` held `[Warning, Error]` at every level. Since `errorLevel` changes the ELM, it belongs in the pinned profile.
- **Syntax errors.** For `define "X": 1 +` followed by `define "Y": 2`, the translator reported `syntax@3:7 Syntax error at "Y"` and `semantic@3:1 Could not resolve identifier define …`. Only `X` (as `Null`) was emitted, and `Y` disappeared. A syntax error can therefore remove a following define completely, and an oracle must not assume one ELM statement per CQL define.
- **Attributing errors to defines requires locators.** Mapping an error's `startLine` into a define's `locator` range attributed every error under the npm and Efficacy profiles. Under the CLI profile (no `EnableLocators`), errors cannot be mapped to defines at all. The per-file run printed `UNMAPPED … 'Syntax error at Z'`.

Recommended record per oracle: `status` (`accepted` | `rejected`), plus every `translator.exceptions` entry `{severity, errorType, message, libraryId, startLine, startChar, endLine, endChar}`. Take the positions from the matching `CqlToElmError` annotation, because the thrown exception's `locator` is a name-mangled `TrackBack` in JS (Efficacy finding). Store this beside the ELM rather than inside it. The ELM itself is meaningful only when the status is `accepted`.

## E4. Wrapping Conformance Suite expressions into Libraries

The loader ([`suite.mjs`](#suitemjs)) uses cql-tests-runner's parser options ([test-loader.ts]) and its per-file wrapping: `library <TestsName> version '1.0.000'` followed by `define "<Group>.<Test>": <expr>`, with `invalid="semantic"` tests left out of the shared Library ([build-cql-command.ts]). Version gating follows `versionSkipReason` ([run-test-core.ts] lines 94–106). Semantic tests each get their own Library.

Results ([`translate-suite.mjs`](#translate-suitemjs)). The sequential run is the first row. The other rows ran five processes concurrently, so their times are inflated by roughly 1.5×.

| Profile | Per-file translate | ELM size | Defines with errors | Per-test translate (2,006 Libraries) | Defines whose ELM differs per-test vs per-file |
| --- | --- | --- | --- | --- | --- |
| `defaultOptions()+EnableResultTypes` (Efficacy) | **5.90 s** | 4.34 MB | 8 (3 `true`, 5 `semantic`) | **26.5 s** | **416** |
| same, `SignatureLevel.All` | 9.6 s* | 4.74 MB | 8 | 34.5 s* | 11 |
| same, `SignatureLevel.None` | 9.2 s* | 3.91 MB | 8 | 34.4 s* | 11 |
| npm `defaultOptions()` | 9.5 s* | 3.29 MB | 8 | – | – |
| CLI defaults | 8.6 s* | 1.60 MB | 5 attributable (no locators) | 34.0 s* | 11 |

\* concurrent run.

Acceptance under the Efficacy profile matches Efficacy's own run: 3 `invalid="true"` tests rejected at compile time, 5 of 9 `semantic` tests rejected, and 4 `semantic` tests accepted (the `Ceiling`/`Floor` Integer-range cases, deviation A-class in #10).

**Order dependence is the main finding.** The same define gives different ELM depending on which defines came before it in the Library.

- **Under `SignatureLevel.Overloads`, `signature` presence depends on history.** This accounts for 411 of the 416 differences. Examples: `Count({DateTime(2014), …})`, `Mode(...)`, `collapse {...}`, `expand {...}` and `Message(...)` carry a `signature` in the per-file Library but none when translated alone. The cause is in [LibraryBuilder.kt] lines 1469–1478: a signature is emitted under `Overloads` when `resolution.operatorHasOverloads`. `OperatorEntry.resolve` sets that flag when more than one signature of the right arity is present ([OperatorEntry.kt] lines 247–275). Generic instantiations get added to the operator's signature set as they are resolved, so an earlier `Count(List<Integer>)` makes a later `Count(List<DateTime>)` look "overloaded". This generalizes deviations B7 (#1856) and B8 (#1137) from #10.
- **Under `All` and `None`, 11 still differ in every profile.** Examples: `TimeInNull`, `TestIncludedInNull` and `ProperInNullRightTrue` (`Null` vs `As(Null)`); `EqualNullEmptyList` (`List<Any>` vs `List<String>` cast); `ProperContains2/4/5` (`List` vs `Query` operand); `CoalesceNullA` and `CoalesceLastList` (result type `Any` vs `String`). Under `defaultOptions()` there are also `Includes123AndEmpty` and `ProperIncludes123AndEmpty`, where the translator picks a different **operator** (`Includes`/`ProperIncludes` alone vs `Contains`/`ProperContains` in the batch).
- **Acceptance itself is order-dependent under the CLI profile.** `EquivTupleJohnJohnFalse` and `EquivTupleJohnJohnFalse2` (`invalid="true"`) are rejected when translated alone. In the per-file Library they are **accepted** as `Equivalent(ToList(Tuple…), ToList(Tuple…))`, because implicit list promotion has been instantiated earlier.

Consequences:

1. **Differential Test oracles should come from one test per Library.** Only then does Elmforge's ELM for a test depend on that test alone. It costs 26.5 s (about 13 ms per Library, matching Efficacy's 13–17 ms per standalone expression), and generation is offline anyway.
2. **Multi-define real-world Libraries still need an answer.** Under `Overloads`, Elmforge cannot match signature presence byte for byte without copying the translator's resolution cache. This is a #12 normalization decision and a #11 divergence decision.
3. Per-file wrapping is still the right speed choice for **engine** runs (E6), where only values matter.

## E5. Libraries with includes

A `createLibrarySourceProvider((id, system, version) => Source|null)` backed by a `Map` resolves `include Common version '1.0.0' called C` ([LibrarySourceProvider.kt]; [`probe-options-errors-includes.mjs`](#probe-options-errors-includesmjs), part 3). Measured:

- **The main ELM keeps the include.** It has `includes.def[0] = {localIdentifier:"C", path:"Common", version:"1.0.0"}`, and the compiled include is available via `translator.libraries` (keys: `Common|1.0.0`).
- **Statement order differs.** The direct translation of `Common` keeps source order `[Double, Zeta, Alpha]`. The include-compiled copy is `[Alpha, Double, Zeta]`, because `compileLibrary` calls `sortStatements`, which sorts by name ([LibraryManager.kt] lines 204–247 and 283–288). The oracle for `Common` must come from translating `Common` directly.
- **Missing include.** It gives `include: Could not load source for library Common, version 1.0.0, namespace uri null.`, followed by two `Could not resolve identifier C` errors.
- **Error inside an include.** It is reported in the **main** Library's annotations, tagged `libraryId:"Common"`, plus a consequential `Main` error ("Internal error: could not determine result type").
- **Pretranslated includes.** With `enableCqlOnly=false`, the manager first tries to load JSON or XML ELM for an include and reuses it if binary-compatible ([LibraryManager.kt] lines 204–216 and 290–328). For oracles, set `enableCqlOnly=true` so includes are always compiled from the pinned CQL. The Efficacy profile row in `oracle.mjs` does this.

## E6. Can `@cqframework/cql/engine` evaluate ELM produced elsewhere?

Yes, through one path, with conditions taken from the source and confirmed by experiment ([`probe-engine-foreign-elm.mjs`](#probe-engine-foreign-elmmjs)).

**How ELM gets in.** `Environment(libraryManager)` resolves every library through `LibraryManager.resolveLibraries` ([CqlEngine.kt] lines 312–330 and 363–370; [Environment.kt] line 113). There is no "load this ELM object" entry point in the JS exports (`engine.exports.d.mts`). `compileLibrary` tries `tryCompiledLibraryElm` first unless `enableCqlOnly` is set. That function asks the source loader for JSON, then XML, through `getLibraryContent(id, type)` ([LibraryManager.kt] lines 204–216 and 290–307). `createLibrarySourceProvider` implements only the CQL path. So the harness passes a **plain JS object** `{getLibrarySource, getLibraryContent}` to `registerProvider`, which Kotlin/JS calls by name. In JS, `type.name` is name-mangled (it read as `undefined`). Use `String(type) === "JSON"` instead.

**Gates.** `generateCompiledLibraryFromElm` applies `checkBinaryCompatibility` ([LibraryManager.kt] lines 309–328 and 410–488):

1. `isVersionCompatible`: `CqlToElmInfo.translatorVersion` must **equal** the running translator's version.
2. `compilerOptionsMatch`: the annotation's option set must **equal** the `LibraryManager`'s enum options.
3. `isSignatureCompatible`: overloaded functions need an `Overloads`/`All` signature level or signatures present.
4. `generateCompiledLibrary` then `require`s `resultTypeName` or `resultTypeSpecifier` on **every statement** (lines 369–373) and resolves operand types for functions.

A reader exception is swallowed, and a failed check returns `null` (line 319, "intentionally ignored"). Either way the manager falls through to the CQL source, which doesn't exist, and the user sees only "Could not load source for library …".

Measured (Library `Sum: 1 + 2`, `Str: 'abc' + 'def'`; ELM from the Efficacy profile; manager with the same options and `enableCqlOnly=false`):

| Input ELM | Result |
| --- | --- |
| Translator ELM as-is | `Sum=3`, `Str='abcdef'` |
| `localId`/`locator`/narrative stripped, `CqlToElmInfo` kept, literal patched `2`→`40` | **`Sum=41`**: the engine ran the supplied ELM, not CQL |
| Same, no `CqlToElmInfo` | "Could not load source for library Foreign …" |
| `translatorOptions` changed to `EnableAnnotations` | same error |
| Statement result types removed | logged `Expression Sum … does not have a result type.`, then same error |
| Result types kept only on statements, stripped from all inner nodes | `Sum=41`, `Str='abcdef'` |

So **Elmforge's ELM runs on the reference engine** if the harness (or Elmforge's output) supplies three things: a `CqlToElmInfo` claiming the engine package's exact version and the manager's option set, result types on statements, and none of the failed `Null` statements. The last point matters for whole Libraries. A per-file Library containing a failed define has a `Null` statement with no result type, so the engine rejects the **whole** Library. My first suite run lost 278 tests that way, until the harness dropped the failed defines.

**Suite run** ([`engine-suite.mjs`](#engine-suitemjs) `kotlin`). One Library per file carries both `"G.T"` and `"G.T:expected"` (the output translated as CQL, per Efficacy). The ELM is handed to the engine as JSON through the plain-object provider. Each define is evaluated with `expressionsByName`, and values are compared with a measurement-grade comparator (type name plus `toString`, Decimal trailing zeros dropped).

- 5.7.0: **1,911 pass, 104 fail, 10.2 s total** (7.3 s of it translation, about 4,000 defines).
- 5.8.0: 1,911 / 104, 9.6 s, with an identical failure list.

Failure classes:

- **Probable engine or translator deviations.** About 22 are `null` where a Boolean was expected (`TestMaxInterval…`, `ProperContains9`, `EqualEmptyListAndEmptyList`, `CombineWithNulls`, `ToTime2-4`). About 13 return the wrong Boolean, including the order-dependent `Includes123AndEmpty` and `ProperContains5`. The 6 `invalid="true"` cases that should error don't, including `DecimalTenthStep`, already #10 A3.
- **Harness gaps.** About 20 failures come from my validate+convert-only UCUM adapter: "1 cannot be converted to g", "unsupported UCUM operation", and calendar words like `days` passed to ucum-lhc.

Classifying these failures is #17 work. The point here is that the loop runs end to end, with no JVM and no Efficacy.

## E7. `cql-execution@3.3.2` as an alternative engine

`cql-execution` takes ELM JSON objects directly: `new Library(elmJson, new Repository({Name: elmJson}))` (installed `lib/runtime/repository.js`). It needs no `CqlToElmInfo`, result types, annotations or locators. In [`probe-cql-execution.mjs`](#probe-cql-executionmjs), fully stripped ELM evaluated `C.Double(2)=4`, `3 'mg' + 2 'g' = 2003 'mg'` and `@2012-01-01T10:00 + 1 day`.

There is one limitation. Model-less Libraries translate to `context: "Unfiltered"`, and `Executor.exec` evaluates those in an `UnfilteredContext` (installed `lib/runtime/executor.js` lines 45–55). That context's `get` doesn't resolve include aliases (`lib/runtime/context.js` lines 437–450). An include function call therefore fails with `lib.getFunction is not a function`. Rewriting each define's `context` to `"Patient"` and supplying one dummy patient works around it.

Suite run (`engine-suite.mjs cqlx`, stripped and typeless ELM, one define per evaluation): **1,823 pass, 192 fail, 33.0 s.** The time is dominated by cloning a Library per define. The failures mix real gaps with my cruder comparator:

- **Real gaps.** About 42 `null` results where a Boolean was expected (`ProperContains*`, `ProperIn*`), plus `HighBoundary`/`LowBoundary` returning `null`.
- **Unsupported features.** Uncertainty objects come back instead of an interval for `DateTimeDurationBetween…`, and some aggregates are unsupported ("Minimum not supported for …").
- **Comparator artifacts.** Long and String are confused (`Number:100` vs `String:100`).

It is a useful **second opinion that tolerates typeless ELM**, but not a reference: it is a separate implementation, not the Reference Translator's companion engine.

## E8. Commit vs cache, given `cargo test` needs only Cargo

What a Rust Differential Test needs at `cargo test` time is the **CQL input**, the **oracle** (status, diagnostics, normalized ELM), and the **profile and provenance**. Today, neither the input nor the oracle exists without Node:

- the suite lives in gitignored `spec/`, built by `node tools/spec/build.ts` (repo `.gitignore`, `tools/spec/build.ts`);
- CI runs only `tools/check.sh`, which is Cargo only (`.github/workflows/ci.yml`; `tools/check.sh`).

| | Commit corpus + oracles | Gitignored cache filled by Node |
| --- | --- | --- |
| `cargo test` with only Cargo | Works | Must skip or fail when the cache is absent. Skipping silently passes Differential Tests on a fresh clone. |
| Licensing | cql-tests is Apache-2.0 (Efficacy finding: `spec/tests/cql-tests/LICENSE`). The translator is Apache-2.0 ([LICENSE]). Derived ELM and wrapped CQL can be committed with an attribution entry in `THIRD_PARTY_NOTICES.md`, which today says only that the suite is downloaded. The HL7 all-rights-reserved notice covers the spec text, schemas and grammar, not cql-tests. | No question arises |
| Staleness | Visible in review: a translator or suite bump shows up as a diff. Needs a freshness check. | Invisible. The cache key has to include translator version + profile + suite commit + source hash. |
| Size (whole suite, one profile) | 4.34 MB raw / 2.49 MB normalized / 0.31 MB gzipped with result types; 1.60 MB raw (0.04 MB gzipped) at the CLI profile | 0 in git |
| Reproducibility | Output is byte-identical across runs and processes (`probe-determinism.mjs`: same hash `e60a9b19bd2c0cc9` twice in-process and in a fresh process) | Same |
| Debuggability | The oracle a failing test compared against sits beside the test | On disk only after a Node run |

**Recommendation for #17:**

- Commit a corpus directory, for example `tests/differential/<suite-file>/<Group>.<Test>/`, holding `input.cql` (one test per Library), `oracle.json` (status, diagnostics and normalized ELM), and one `PROVENANCE` file per corpus (translator version and `gitHead`, full profile, suite commit, generator script hash).
- Generate it with `node tools/oracle/generate.ts`, a plain Node 24 script with a pinned `package.json`/lockfile under `tools/oracle/`, separate from the Cargo workspace.
- Add a separate CI job (Node 24) that regenerates the corpus and runs `git diff --exit-code`.
- Run engine Conformance Suite runs as an opt-in Node job, not inside `cargo test`.

This mirrors Efficacy's reasoning while reaching the opposite storage choice. Efficacy's harness runs under Bun, where Node-side tooling is first-class. Elmforge's `cargo test` has no JS runtime (Efficacy finding: "Recommended delivery … gitignored cache").

## E9. v5.7.0 vs v5.8.0 for the oracle

**What changed.** The v5.8.0 release notes list six PRs ([v5.8.0 release]). The `v5.7.0...v5.8.0` compare touches only two `cql-to-elm` files ([compare]): `Cql2ElmVisitor.kt` (+4 lines) and the new `FunctionOverloadReconciler.kt`. The reconciler (#1889) runs after all statements compile. It groups `FunctionDef`s by name plus **target-substituted** operand QNames (`dataTypeToQName`). Bodies are canonicalized with `localId`, `locator`, `annotation`, `resultTypeName` and `resultTypeSpecifier` stripped and operand names made positional. Equal bodies are collapsed to the first `FunctionDef`, and different bodies get a `CqlSemanticException`. Scope is a single Library, not across includes ([FunctionOverloadReconciler.kt @ v5.8.0]). The other changes are `elm-fhir` data requirements (JVM-only, not in the npm package's exports) and engine caching (`PropertyEvaluator` path cache, `State` cross-library resolution cache).

**Measured:**

- **Suite oracles.** Per-file Efficacy-profile ELM for all 16 Libraries was **byte-identical** between 5.7.0 and 5.8.0 once `translatorVersion` was equalized. All 2,006 normalized defines were equal.
- **Engine results.** Identical failure lists (E6).
- **System-only function collisions** ([`probe-overloads-58.mjs`](#probe-overloads-58mjs)). Results were the same on both versions:
  - two `F(Integer)` with equal bodies give 1 `FunctionDef`;
  - two `F(Integer)` with **different** bodies are accepted silently with 1 `FunctionDef`, keeping the **first** body (`x + 1`), with no warning;
  - `F(Integer)` plus `F(Decimal)` give 2.

So the #1889 difference arises only when distinct declared types share a runtime QName through a Model Info `target` mapping, such as QI-Core profiles over FHIR. System-only content cannot produce that.

**Record for the oracle:**

1. Pin 5.7.0 for the walking skeleton. There is no System-only reason to move.
2. When FHIR/QI-Core Model Info enters scope, oracles for Libraries whose same-named functions differ only by profile type will change: they get collapsed `FunctionDef`s or a new semantic error.
3. The silent "keep the first, drop the second" on exact-duplicate signatures, in both versions, is a #11 divergence candidate. The spec says duplicate signatures are ambiguous (#10 B10).
4. The Kotlin engine's version gate (E6) means the injected `CqlToElmInfo.translatorVersion` must track whichever engine version the harness pins.

## Recommendations (for #17, #12, #11)

1. **Oracle generator.** One Node 24 module wraps `@cqframework/cql@5.7.0` (exact pin, lockfile) with one explicit profile object per oracle set:
   - a fresh `LibraryManager` per Library;
   - System Model Info registered by hand, and the UCUM validate service from `@lhncbc/ucum-lhc`;
   - `enableCqlOnly=true`, with includes served from an in-memory map.
2. **Status first.** Record `translator.exceptions` (all severities) and the error annotations as data. Compare acceptance and diagnostics before any ELM. Treat `Null` statements as meaningless when status is `rejected`.
3. **Corpus.** Use one Conformance Suite test per Library for Differential Tests, because per-file wrapping changed 416 (Overloads) or 11 (All/None) defines. Translate included Libraries separately for their own oracles.
4. **Storage.** Commit corpus + normalized oracles + provenance, attribute Apache-2.0 in `THIRD_PARTY_NOTICES.md`, and check freshness in a Node CI job. `cargo test` reads files only.
5. **End-to-end runs.** Use `@cqframework/cql/engine` in a Node job, fed Elmforge ELM through a plain-object `LibrarySourceProvider`, with a harness-injected `CqlToElmInfo` (exact version and option set) and statement result types. Use per-file Libraries with failed defines removed. `cql-execution` is an optional typeless cross-check.

## Open questions

1. **Signature level and history dependence (#12).** Under `Overloads`, a multi-define Library's `signature` presence depends on earlier defines. Do oracles use `SignatureLevel.All` (history-free in 2,006 − 11 cases), or does normalization ignore `signature` presence on System operators? Either way, Efficacy currently consumes `Overloads` output.
2. **Elmforge's own stance on the 11 residual cases (#11).** In these cases translator ELM, and sometimes acceptance, depends on definition order. Elmforge should give the history-free answer. Which one is canonical: the solo translation?
3. **Should Elmforge emit `CqlToElmInfo`?** The reference engine requires it, and requires statement result types, to load external ELM. Emitting a translator-version claim would be dishonest provenance. A harness-side shim is cleaner. Decide under #12 or #17.

## Scripts (inline)

All scripts lived in `/tmp/elmforge-exp/scripts/`. Dependencies were installed in `/tmp/elmforge-exp/deps` with:

```sh
cd /tmp/elmforge-exp/deps && npm init -y && npm install --no-audit --no-fund \
  @cqframework/cql@5.7.0 cql58@npm:@cqframework/cql@5.8.0 @lhncbc/ucum-lhc@8.0.1 \
  fast-xml-parser@5.12.1 cql-execution@3.3.2
```

Commands run (Node v24.18.0):

```sh
node probe-options-errors-includes.mjs
node probe-warnings.mjs
node translate-suite.mjs efficacy --per-test --out /tmp/elmforge-exp/out/efficacy-570   # sequential timing run
node translate-suite.mjs efficacyAll|efficacyNone|cliDefault --per-test                  # concurrent
node translate-suite.mjs npmDefault
CQL_PKG=cql58 node translate-suite.mjs efficacy --out /tmp/elmforge-exp/out/efficacy-580
node show-diff.mjs /tmp/elmforge-exp/order-diffs-efficacy.json -v
node probe-engine-foreign-elm.mjs
node engine-suite.mjs kotlin; CQL_PKG=cql58 node engine-suite.mjs kotlin; node engine-suite.mjs cqlx
node probe-cql-execution.mjs
node probe-overloads-58.mjs; CQL_PKG=cql58 node probe-overloads-58.mjs
node probe-determinism.mjs   # twice
```

### `oracle.mjs`

```js
// Minimal Reference Translator wrapper for Differential Test oracles.
// Usage: import { translate } from "./oracle.mjs"; translate(cql, profile, { includes })
// Set CQL_PKG=cql58 to load @cqframework/cql@5.8.0 (installed under that alias) instead of 5.7.0.
import { createRequire } from "node:module";
const require = createRequire("/tmp/elmforge-exp/deps/package.json");
const pkg = process.env.CQL_PKG ?? "@cqframework/cql";
const t0 = performance.now();
const c2e = await import(require.resolve(`${pkg}/cql-to-elm`));
const { SystemModelInfoProvider } = await import(require.resolve(`${pkg}/cql`));
export const importMs = performance.now() - t0;
const ucum = require("@lhncbc/ucum-lhc");
const utils = ucum.UcumLhcUtils.getInstance();
const unsupported = () => {
  throw new Error("unsupported UCUM operation");
};
// Built once: the translator only ever calls validate(); convert is supplied for engine use.
export const ucumService = c2e.createUcumService(
  (value, from, to) => {
    const r = utils.convertUnitTo(from, Number(value), to);
    if (r.status !== "succeeded") throw new Error(r.msg.join("; "));
    return String(r.toVal);
  },
  (unit) => {
    const r = utils.validateUnitString(unit);
    return r.status === "valid" ? null : r.msg[0] ?? "invalid unit";
  },
  unsupported,
  unsupported,
);

// A complete option profile. Every field is written explicitly; nothing is inherited from defaults.
export const PROFILES = {
  // npm CqlCompilerOptions.defaultOptions() (what the README path gives you)
  npmDefault: {
    options: ["EnableAnnotations", "EnableLocators", "DisableListDemotion", "DisableListPromotion"],
    signatureLevel: "Overloads",
    compatibilityLevel: "1.5",
    errorLevel: "Info",
    enableCqlOnly: false,
    validateUnits: true,
  },
  // Efficacy's profile: defaultOptions() + EnableResultTypes
  efficacy: {
    options: ["EnableAnnotations", "EnableLocators", "DisableListDemotion", "DisableListPromotion", "EnableResultTypes"],
    signatureLevel: "Overloads",
    compatibilityLevel: "1.5",
    errorLevel: "Info",
    enableCqlOnly: true,
    validateUnits: true,
  },
  // CLI defaults (cql-to-elm-cli Main.kt): no enum options except list promotion/demotion left enabled, SignatureLevel.None
  cliDefault: {
    options: [],
    signatureLevel: "None",
    compatibilityLevel: "1.5",
    errorLevel: "Info",
    enableCqlOnly: false,
    validateUnits: false,
  },
};

PROFILES.efficacyAll = { ...PROFILES.efficacy, signatureLevel: "All" };
PROFILES.efficacyNone = { ...PROFILES.efficacy, signatureLevel: "None" };

export function makeOptions(profile) {
  const o = new c2e.CqlCompilerOptions(); // empty option set, then set every field
  o.setOptions(profile.options.map((n) => c2e.CqlCompilerOptions.Options.valueOf(n)));
  o.signatureLevel = c2e.LibraryBuilder.SignatureLevel.valueOf(profile.signatureLevel);
  o.compatibilityLevel = profile.compatibilityLevel;
  o.errorLevel = c2e.CqlCompilerException.ErrorSeverity.valueOf(profile.errorLevel);
  o.enableCqlOnly = profile.enableCqlOnly;
  o.validateUnits = profile.validateUnits;
  return o;
}

// includes: Map<"Name" | "Name|version", cqlText>
export function makeLibraryManager(profile, includes = new Map()) {
  const modelManager = new c2e.ModelManager();
  modelManager.modelInfoLoader.registerModelInfoProvider(new SystemModelInfoProvider());
  const lm = new c2e.LibraryManager(modelManager, makeOptions(profile), null, ucumService);
  lm.librarySourceLoader.registerProvider(
    c2e.createLibrarySourceProvider((id, _system, version) => {
      const cql = includes.get(`${id}|${version}`) ?? includes.get(id);
      return cql == null ? null : c2e.stringAsSource(cql);
    }),
  );
  return lm;
}

function exceptionToData(e) {
  return {
    severity: e.severity?.name,
    type: e.errorType?.name ?? e.type?.name,
    message: e.message,
  };
}

export function translate(cql, profile, { includes } = {}) {
  const lm = makeLibraryManager(profile, includes);
  const t = performance.now();
  let translator;
  try {
    translator = c2e.CqlTranslator.fromText(cql, lm);
  } catch (e) {
    // Hard failure (rare): report as data, never as an exception to the caller.
    return { ok: false, crashed: String(e?.message ?? e), elm: null, errors: [], ms: performance.now() - t };
  }
  const json = translator.toJson();
  const ms = performance.now() - t;
  const elm = JSON.parse(json);
  const annotations = elm.library.annotation ?? [];
  const errorAnnotations = annotations.filter((a) => a.type === "CqlToElmError");
  const exceptions = translator.exceptions.asJsReadonlyArrayView().map(exceptionToData);
  const errors = translator.errors.asJsReadonlyArrayView().map(exceptionToData);
  return {
    ok: errors.length === 0,
    elm,
    json,
    errors, // from the translator API (severity Error only)
    exceptions, // all severities
    errorAnnotations, // CqlToElmError entries in the ELM (filtered by errorLevel)
    info: annotations.find((a) => a.type === "CqlToElmInfo"),
    ms,
    translator,
  };
}

export { c2e };
```

### `suite.mjs`

```js
// Load the pinned Conformance Suite and wrap expressions into Libraries.
import fs from "node:fs";
import path from "node:path";
import { createRequire } from "node:module";
const require = createRequire("/tmp/elmforge-exp/deps/package.json");
const { XMLParser } = require("fast-xml-parser");

export const SUITE_DIR =
  process.env.CQL_TESTS_DIR ?? "/home/mg/.t3/worktrees/elmforge/t3-56c47f79/spec/tests/cql-tests/tests/cql";

// Same parser options as cql-tests-runner src/loaders/test-loader.ts
const parser = new XMLParser({
  ignoreAttributes: false,
  attributeNamePrefix: "",
  parseTagValue: false,
  isArray: (_n, jpath) => typeof jpath === "string" && ["tests.group", "tests.group.test"].includes(jpath),
  textNodeName: "text",
});

const text = (x) => (x == null ? undefined : typeof x === "string" ? x : x.text);
const cmp = (a, b) => {
  const pa = a.split(".").map(Number), pb = b.split(".").map(Number);
  for (let i = 0; i < Math.max(pa.length, pb.length); i++) {
    const d = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (d) return Math.sign(d);
  }
  return 0;
};

export function loadSuite(target = "1.5.3") {
  const files = [];
  for (const f of fs.readdirSync(SUITE_DIR).filter((f) => f.endsWith(".xml")).sort()) {
    const t = parser.parse(fs.readFileSync(path.join(SUITE_DIR, f), "utf8")).tests;
    const tests = [];
    for (const g of t.group ?? []) {
      for (const tc of g.test ?? []) {
        const version = tc.version ?? g.version ?? t.version;
        const versionTo = tc.versionTo ?? g.versionTo;
        const skip =
          (version && cmp(target, version) < 0 && `version ${version}`) ||
          (versionTo && cmp(target, versionTo) > 0 && `versionTo ${versionTo}`) ||
          null;
        const out = Array.isArray(tc.output) ? tc.output[0] : tc.output;
        tests.push({
          file: t.name,
          group: g.name,
          name: tc.name,
          expression: text(tc.expression),
          invalid: (typeof tc.expression === "object" && tc.expression.invalid) || "false",
          output: text(out),
          skip,
        });
      }
    }
    files.push({ name: t.name, tests });
  }
  return files;
}

export const defineName = (t) => `${t.group}.${t.name}`;

// One Library per file (as cql-tests-runner build-cql-command.ts does), semantic tests excluded.
export function wrapFile(name, tests, { withExpected = false } = {}) {
  let body = `library ${name} version '1.0.000'\n\n`;
  for (const t of tests) {
    body += `define "${defineName(t)}": ${t.expression}\n\n`;
    if (withExpected && t.output !== undefined) body += `define "${defineName(t)}:expected": ${t.output}\n\n`;
  }
  return body;
}

// One Library per test.
export function wrapOne(t, { withExpected = false } = {}) {
  return wrapFile(`T_${t.group}_${t.name}`.replace(/[^A-Za-z0-9_]/g, "_"), [t], { withExpected });
}

// Strip only source-position and narrative fields; keep types, signatures, conversions, order.
export function normalize(node) {
  if (Array.isArray(node)) return node.map(normalize);
  if (node && typeof node === "object") {
    const o = {};
    for (const [k, v] of Object.entries(node)) {
      if (k === "localId" || k === "locator" || k === "annotation") continue;
      o[k] = normalize(v);
    }
    return o;
  }
  return node;
}
```

### `probe-options-errors-includes.mjs`

```js
// Probe: per-Library option control, rejection capture, includes.
// Run: node probe-options-errors-includes.mjs
import { translate, PROFILES, importMs } from "./oracle.mjs";

console.log(`node ${process.version}; import ${importMs.toFixed(0)} ms`);

// 1. Options are per LibraryManager: two profiles, same source, interleaved, no cross-talk.
const promo = `library Promo version '1'
define function F(x List<Integer>): Count(x)
define "Promoted": F(1)
define "Demoted": 1 + {2}`;
for (const name of ["npmDefault", "cliDefault", "npmDefault"]) {
  const r = translate(promo, PROFILES[name]);
  console.log(name, "ok:", r.ok, "errors:", r.errors.map((e) => e.message), "info:", JSON.stringify(r.info));
}

// 2. Rejections as data: a failing define is still emitted as Null; errors carry positions.
const bad = `library Bad version '1'
define "Good": 1 + 1
define "TypeErr": 1 + 'a'
define "Partial": 2 + (3 + 'b')
define "UnitErr": 5 'furlongs'
define "Warn": 1 = 1.0`;
const r = translate(bad, { ...PROFILES.efficacy, options: [...PROFILES.efficacy.options, "EnableDetailedErrors"] });
console.log("bad ok:", r.ok, "api errors:", r.errors.length, "all exceptions:", r.exceptions.length);
for (const a of r.errorAnnotations) console.log("  annot", JSON.stringify(a));
for (const d of r.elm.library.statements.def) console.log("  def", d.name, JSON.stringify(d.expression).slice(0, 120));
for (const lvl of ["Info", "Warning", "Error"]) {
  const r2 = translate(bad, { ...PROFILES.efficacy, errorLevel: lvl });
  console.log(`errorLevel ${lvl}: annotations ${r2.errorAnnotations.length}, api errors ${r2.errors.length}, exceptions ${r2.exceptions.length}`);
}
// Syntax error
const syn = translate(`library Syn version '1'\ndefine "X": 1 +\ndefine "Y": 2`, PROFILES.efficacy);
console.log("syntax ok:", syn.ok, syn.errorAnnotations.map((a) => `${a.errorType}@${a.startLine}:${a.startChar} ${a.message}`));
console.log("syntax defs:", (syn.elm.library.statements?.def ?? []).map((d) => `${d.name}=${d.expression?.type}`));

// 3. Includes, resolved from an in-memory map.
const common = `library Common version '1.0.0'
define function Double(x Integer): x * 2
define "Zeta": 26
define "Alpha": 1`;
const main = `library Main version '1.0.0'
include Common version '1.0.0' called C
define "Four": C.Double(2)
define "AlphaRef": C."Alpha"`;
const inc = translate(main, PROFILES.efficacy, { includes: new Map([["Common|1.0.0", common]]) });
console.log("include ok:", inc.ok, "includes:", JSON.stringify(inc.elm.library.includes));
const libs = inc.translator.libraries.asJsReadonlyMapView();
console.log("translator.libraries keys:", [...libs.keys()].map((k) => `${k.id}|${k.version}`));
const direct = translate(common, PROFILES.efficacy);
const viaInclude = [...libs.entries()].find(([k]) => k.id === "Common")?.[1];
console.log(
  "Common statement order direct:", direct.elm.library.statements.def.map((d) => d.name),
  "via include:", viaInclude?.statements?.def?.asJsReadonlyArrayView?.().map((d) => d.name) ?? "n/a",
);
// Missing include, and an error inside an included library
const missing = translate(main, PROFILES.efficacy, { includes: new Map() });
console.log("missing include:", missing.errorAnnotations.map((a) => `${a.errorType}: ${a.message}`));
const brokenCommon = common.replace("x * 2", "x * 'two'");
const broken = translate(main, PROFILES.efficacy, { includes: new Map([["Common|1.0.0", brokenCommon]]) });
console.log("broken include:", broken.ok, broken.errorAnnotations.map((a) => JSON.stringify(a)));
```

### `probe-warnings.mjs`

```js
// Probe: does errorLevel filter warnings out of library.annotation?
import { translate, PROFILES } from "./oracle.mjs";
const src = `library W version '1'
define "A": 1
define "B": ({1, 2}) A return A
define "C": 1 + 'x'`;
for (const lvl of ["Info", "Warning", "Error"]) {
  const r = translate(src, { ...PROFILES.efficacy, errorLevel: lvl });
  console.log(lvl, "annotations:", r.errorAnnotations.map((a) => `${a.errorSeverity}: ${a.message}`), "exceptions:", r.exceptions.map((e) => e.severity));
}
```

### `translate-suite.mjs`

```js
// Translate the Conformance Suite with a pinned profile; per-file and (optionally) per-test wrapping.
// Run: node translate-suite.mjs <profile> [--per-test] [--out DIR]
import fs from "node:fs";
import path from "node:path";
import { translate, PROFILES, importMs } from "./oracle.mjs";
import { loadSuite, wrapFile, wrapOne, defineName, normalize } from "./suite.mjs";

const profileName = process.argv[2] ?? "efficacy";
const perTest = process.argv.includes("--per-test");
const outDir = process.argv.includes("--out") ? process.argv[process.argv.indexOf("--out") + 1] : null;
const profile = PROFILES[profileName];

const files = loadSuite("1.5.3");
const all = files.flatMap((f) => f.tests);
const live = all.filter((t) => !t.skip);
const count = (xs, k) => xs.reduce((m, x) => ((m[k(x)] = (m[k(x)] ?? 0) + 1), m), {});
console.log(`node ${process.version} pkg=${process.env.CQL_PKG ?? "@cqframework/cql"} import=${importMs.toFixed(0)}ms profile=${profileName}`);
console.log(`tests parsed=${all.length} gated-out=${all.length - live.length} live=${live.length}`, count(live, (t) => t.invalid));

// Map each error annotation to the define whose locator line range contains it.
function errorsByDefine(elm) {
  const defs = (elm.library.statements?.def ?? []).filter((d) => d.locator);
  const ranges = defs.map((d) => {
    const [a, b] = d.locator.split("-");
    return { name: d.name, from: Number(a.split(":")[0]), to: Number((b ?? a).split(":")[0]) };
  });
  const m = new Map();
  for (const e of (elm.library.annotation ?? []).filter((a) => a.type === "CqlToElmError" && a.errorSeverity === "error")) {
    const hit = ranges.find((r) => e.startLine >= r.from && e.startLine <= r.to)?.name ?? "<library>";
    m.set(hit, [...(m.get(hit) ?? []), e.message]);
  }
  return m;
}

const perFileDefs = new Map(); // define name -> normalized JSON string
const results = []; // {test, errors[]}
let tFile = 0, bytes = 0;
const t0 = performance.now();
for (const f of files) {
  const batch = f.tests.filter((t) => !t.skip && t.invalid !== "semantic");
  const solo = f.tests.filter((t) => !t.skip && t.invalid === "semantic");
  const r = translate(wrapFile(f.name, batch), profile);
  tFile += r.ms;
  bytes += r.json.length;
  if (outDir) {
    fs.mkdirSync(outDir, { recursive: true });
    fs.writeFileSync(path.join(outDir, `${f.name}.json`), r.json);
  }
  const errs = errorsByDefine(r.elm);
  if (errs.has("<library>")) console.log("UNMAPPED", f.name, errs.get("<library>"));
  for (const d of r.elm.library.statements?.def ?? []) perFileDefs.set(d.name, JSON.stringify(normalize(d)));
  for (const t of batch) results.push({ t, errors: errs.get(defineName(t)) ?? [] });
  for (const t of solo) {
    const s = translate(wrapOne(t), profile);
    tFile += s.ms;
    results.push({ t, errors: s.errors.map((e) => e.message) });
  }
}
const wall = performance.now() - t0;
const failed = results.filter((x) => x.errors.length);
console.log(`per-file: libraries=${files.length} translate=${(tFile / 1000).toFixed(2)}s wall=${(wall / 1000).toFixed(2)}s ELM=${(bytes / 1e6).toFixed(2)}MB`);
console.log(`defines ok=${results.length - failed.length} with-errors=${failed.length}`, count(failed, (x) => x.t.invalid));
for (const x of failed) console.log(`  ERR [${x.t.invalid}] ${x.t.file}/${defineName(x.t)}: ${x.errors[0].slice(0, 110)}`);
const semanticAccepted = results.filter((x) => x.t.invalid === "semantic" && !x.errors.length);
console.log(`semantic tests accepted by translator: ${semanticAccepted.length}`, semanticAccepted.map((x) => x.t.name));
if (outDir) fs.writeFileSync(path.join(outDir, "_defs.json"), JSON.stringify(Object.fromEntries(perFileDefs)));

if (perTest) {
  let tOne = 0, diffs = [];
  const t1 = performance.now();
  for (const t of live.filter((t) => t.invalid !== "semantic")) {
    const r = translate(wrapOne(t), profile);
    tOne += r.ms;
    const d = r.elm.library.statements?.def?.find((d) => d.name === defineName(t));
    const a = JSON.stringify(normalize(d)), b = perFileDefs.get(defineName(t));
    if (a !== b) diffs.push({ t, solo: a, batch: b });
  }
  console.log(`per-test: libraries=${live.length - live.filter((t) => t.invalid === "semantic").length} translate=${(tOne / 1000).toFixed(2)}s wall=${((performance.now() - t1) / 1000).toFixed(2)}s`);
  console.log(`defines whose normalized ELM differs per-test vs per-file: ${diffs.length}`);
  for (const x of diffs.slice(0, 40)) console.log(`  DIFF ${x.t.file}/${defineName(x.t)}: ${x.t.expression.slice(0, 80)}`);
  fs.writeFileSync(`/tmp/elmforge-exp/order-diffs-${profileName}.json`, JSON.stringify(diffs, null, 1));
}
```

### `show-diff.mjs`

```js
// Print the first differing path between per-test and per-file ELM for selected order-diff entries.
import fs from "node:fs";
const diffs = JSON.parse(fs.readFileSync(process.argv[2], "utf8"));
function firstDiff(a, b, p = "$") {
  if (JSON.stringify(a) === JSON.stringify(b)) return null;
  if (a && b && typeof a === "object" && typeof b === "object") {
    for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) {
      const d = firstDiff(a[k], b[k], `${p}.${k}`);
      if (d) return d;
    }
  }
  return `${p}: solo=${JSON.stringify(a)?.slice(0, 160)} | batch=${JSON.stringify(b)?.slice(0, 160)}`;
}
const kinds = {};
for (const x of diffs) {
  const d = firstDiff(JSON.parse(x.solo), JSON.parse(x.batch));
  const key = d.replace(/\$[^:]*\./, "").split(":")[0].replace(/\.\d+/g, "[]");
  const k2 = d.match(/\.(\w+): solo/)?.[1];
  kinds[k2] = (kinds[k2] ?? 0) + 1;
  if (process.argv[3] === "-v") console.log(x.t.name, "=>", d);
}
console.log(kinds);
```

### `probe-engine-foreign-elm.mjs`

```js
// Probe: can @cqframework/cql/engine evaluate ELM JSON that the translator did not just produce?
// Run: node probe-engine-foreign-elm.mjs
import { createRequire } from "node:module";
import { translate, PROFILES, makeLibraryManager, c2e } from "./oracle.mjs";
const require = createRequire("/tmp/elmforge-exp/deps/package.json");
const eng = await import(require.resolve("@cqframework/cql/engine"));

const cql = `library Foreign version '1.0.0'
define "Sum": 1 + 2
define "Str": 'abc' + 'def'`;
const ref = translate(cql, PROFILES.efficacy).elm;

// A LibrarySourceProvider written in plain JS: serves ELM JSON for one library, never CQL.
function elmProvider(elmById) {
  return {
    getLibrarySource: () => null,
    getLibraryContent: (id, type) => {
      const elm = elmById.get(id.id);
      // Kotlin enum: .name is mangled in JS, toString() is not
      return elm && String(type) === "JSON" ? c2e.stringAsSource(JSON.stringify(elm)) : null;
    },
  };
}

function evaluate(elm, profile = { ...PROFILES.efficacy, enableCqlOnly: false }) { // enableCqlOnly would skip ELM lookup
  const lm = makeLibraryManager(profile); // same options as the CqlToElmInfo must claim
  lm.librarySourceLoader.clearProviders();
  lm.librarySourceLoader.registerProvider(elmProvider(new Map([[elm.library.identifier.id, elm]])));
  const engine = new eng.CqlEngine(new eng.Environment(lm));
  const lp = new eng.EvaluationParams.LibraryParams.Builder().build();
  const b = new eng.EvaluationParams.Builder();
  b.libraryByName(elm.library.identifier.id, lp);
  try {
    const res = engine.evaluate(b.build());
    if (res.hasExceptions()) return "EXC " + [...res.exceptions.asJsReadonlyMapView().values()].map((e) => e.message).join("; ");
    const r = res.onlyResultOrThrow.expressionResults.asJsReadonlyMapView();
    return Object.fromEntries([...r.entries()].map(([k, v]) => [k, String(v.value)]));
  } catch (e) {
    return "THROW " + e.message.slice(0, 200) + (process.env.STACK ? e.stack : "");
  }
}

const clone = (x) => structuredClone(x);
const strip = (n) =>
  Array.isArray(n) ? n.map(strip)
  : n && typeof n === "object" ? Object.fromEntries(Object.entries(n).filter(([k]) => !["localId", "locator", "annotation"].includes(k)).map(([k, v]) => [k, strip(v)]))
  : n;

console.log("1 translator ELM as-is:", evaluate(ref));

// 2 "Foreign" ELM: no localId/locator/narrative, and a patched literal (proves the engine runs this ELM, not CQL).
const foreign = strip(clone(ref));
foreign.library.statements.def.find((d) => d.name === "Sum").expression.operand[1].value = "40";
foreign.library.annotation = [ref.library.annotation.find((a) => a.type === "CqlToElmInfo")];
console.log("2 stripped + patched, CqlToElmInfo kept:", evaluate(foreign));

// 3 Same, but no CqlToElmInfo (what a non-translator compiler would naturally emit).
const noInfo = clone(foreign);
noInfo.library.annotation = [];
console.log("3 no CqlToElmInfo:", evaluate(noInfo));

// 4 CqlToElmInfo with a different option string than the LibraryManager's.
const wrongOpts = clone(foreign);
wrongOpts.library.annotation[0].translatorOptions = "EnableAnnotations";
console.log("4 mismatched translatorOptions:", evaluate(wrongOpts));

// 5 No result types on statements.
const noTypes = clone(foreign);
for (const d of noTypes.library.statements.def) { delete d.resultTypeName; delete d.resultTypeSpecifier; }
console.log("5 statements without resultTypeName:", evaluate(noTypes));

// 6 Result types only on statements (stripped from every inner node).
const defTypesOnly = clone(foreign);
const dropInner = (n) => { if (Array.isArray(n)) n.forEach(dropInner); else if (n && typeof n === "object") { delete n.resultTypeName; delete n.resultTypeSpecifier; Object.values(n).forEach(dropInner); } };
for (const d of defTypesOnly.library.statements.def) dropInner(d.expression);
console.log("6 result types on statements only:", evaluate(defTypesOnly));
```

### `engine-suite.mjs`

```js
// Run the Conformance Suite end to end on ELM JSON handed to an engine as data.
// Run: node engine-suite.mjs kotlin|cqlx
import { createRequire } from "node:module";
import { translate, PROFILES, makeLibraryManager, c2e } from "./oracle.mjs";
import { loadSuite, wrapFile, wrapOne, defineName } from "./suite.mjs";
const require = createRequire("/tmp/elmforge-exp/deps/package.json");
const which = process.argv[2] ?? "kotlin";
const profile = PROFILES.efficacy; // result types on: the Kotlin engine requires them on statements

const files = loadSuite("1.5.3");
const stats = { pass: 0, fail: 0, examples: [] };
const tally = (ok, t, why) => {
  ok ? stats.pass++ : stats.fail++;
  if (!ok) stats.examples.push(`[${t.invalid}] ${t.file}/${defineName(t)}: ${why}`);
};

// ---- engine adapters: evaluate(elm, names) -> Map(name -> {value} | {error})
let evaluate, canon;
if (which === "kotlin") {
  const eng = await import(require.resolve(`${process.env.CQL_PKG ?? "@cqframework/cql"}/engine`));
  canon = (v) => {
    if (v == null) return "null";
    if (v instanceof eng.List) return `[${eng.iterableToList(v).asJsReadonlyArrayView().map(canon).join(",")}]`;
    // Decimal scale is not part of CQL equality: drop trailing zeros (measurement-grade comparator)
    return `${eng.getNamedTypeForCqlValue(v)?.toString()}:${String(v).replace(/(\d\.\d*?)0+(?!\d)/g, "$1").replace(/(\d)\.(?!\d)/g, "$1")}`;
  };
  evaluate = (elm, names) => {
    const lm = makeLibraryManager({ ...profile, enableCqlOnly: false });
    lm.librarySourceLoader.clearProviders();
    lm.librarySourceLoader.registerProvider({
      getLibrarySource: () => null,
      getLibraryContent: (id, type) =>
        id.id === elm.library.identifier.id && String(type) === "JSON" ? c2e.stringAsSource(JSON.stringify(elm)) : null,
    });
    const engine = new eng.CqlEngine(new eng.Environment(lm));
    const out = new Map();
    for (const n of names) {
      const lp = new eng.EvaluationParams.LibraryParams.Builder();
      lp.expressionsByName([n]);
      const b = new eng.EvaluationParams.Builder();
      b.libraryByName(elm.library.identifier.id, lp.build());
      try {
        const res = engine.evaluate(b.build());
        if (res.hasExceptions()) out.set(n, { error: [...res.exceptions.asJsReadonlyMapView().values()][0].message });
        else out.set(n, { value: canon(res.onlyResultOrThrow.getByName(n)?.value) });
      } catch (e) {
        out.set(n, { error: String(e.message) });
      }
    }
    return out;
  };
} else {
  const cqlx = require("cql-execution");
  const strip = (n) =>
    Array.isArray(n) ? n.map(strip)
    : n && typeof n === "object"
      ? Object.fromEntries(Object.entries(n).filter(([k]) => !["localId", "locator", "annotation", "resultTypeName", "resultTypeSpecifier"].includes(k)).map(([k, v]) => [k, strip(v)]))
      : n;
  canon = (v) => {
    if (v == null) return "null";
    if (Array.isArray(v)) return `[${v.map(canon).join(",")}]`;
    if (typeof v === "object" && v.constructor === Object) return `{${Object.keys(v).sort().map((k) => `${k}:${canon(v[k])}`).join(",")}}`;
    if (v?.isInterval) return `Interval${v.lowClosed ? "[" : "("}${canon(v.low)},${canon(v.high)}${v.highClosed ? "]" : ")"}`;
    if (v?.isQuantity) return `Quantity:${v.value}'${v.unit}'`;
    return `${v?.constructor?.name ?? typeof v}:${v?.isDateTime || v?.isDate ? v.toString() : String(v)}`;
  };
  const one = { id: "p1", getId: () => "p1", findRecords: () => [] };
  evaluate = async (elm0, names) => {
    const elm = strip(elm0); // typeless, provenance-free ELM, as a foreign compiler might emit
    const out = new Map();
    for (const n of names) {
      const e = structuredClone(elm);
      e.library.statements.def = e.library.statements.def.filter((d) => d.name === n).map((d) => ({ ...d, context: "Patient" }));
      let done = false;
      const src = { currentPatient: async () => (done ? undefined : one), nextPatient: async () => ((done = true), undefined) };
      try {
        const res = await new cqlx.Executor(new cqlx.Library(e)).exec(src, cqlx.DateTime.parse("2026-11-27T00:00:00.000Z"));
        out.set(n, { value: canon(res.patientResults.p1[n]) });
      } catch (err) {
        out.set(n, { error: String(err.message).split("\n").find((l) => l.includes("Error Message")) ?? String(err.message).slice(0, 100) });
      }
    }
    return out;
  };
}

const t0 = performance.now();
let tTranslate = 0;
for (const f of files) {
  const live = f.tests.filter((t) => !t.skip);
  for (const t of live.filter((t) => t.invalid === "semantic")) {
    const r = translate(wrapOne(t), profile);
    tTranslate += r.ms;
    tally(!r.ok, t, "translated cleanly; expected a semantic error");
  }
  const batch = live.filter((t) => t.invalid !== "semantic");
  const r = translate(wrapFile(f.name, batch, { withExpected: true }), profile);
  tTranslate += r.ms;
  const failedLines = new Set(r.errorAnnotations.filter((a) => a.errorSeverity === "error").map((a) => a.startLine));
  const defs = new Map(r.elm.library.statements.def.map((d) => [d.name, d]));
  const translateErr = (n) => {
    const d = defs.get(n);
    if (!d?.locator) return false;
    const [a, b] = d.locator.split("-").map((x) => Number(x.split(":")[0]));
    return [...failedLines].some((l) => l >= a && l <= (b || a));
  };
  const names = batch.flatMap((t) => [defineName(t), ...(t.output !== undefined ? [`${defineName(t)}:expected`] : [])]);
  // Drop defines that failed to translate: they are Null with no result type, and one such
  // statement makes the Kotlin LibraryManager reject the whole ELM Library.
  const elm = structuredClone(r.elm);
  elm.library.statements.def = elm.library.statements.def.filter((d) => !translateErr(d.name));
  const res = await evaluate(elm, names.filter((n) => !translateErr(n)));
  for (const t of batch) {
    const n = defineName(t);
    const actual = translateErr(n) ? { error: "translation error" } : res.get(n);
    if (t.invalid === "true") { tally(!!actual.error, t, `expected an error, got ${actual.value}`); continue; }
    const exp = res.get(`${n}:expected`);
    if (actual.error) { tally(false, t, `error: ${actual.error.slice(0, 100)}`); continue; }
    if (!exp || exp.error) { tally(false, t, `expected-side error ${exp?.error}`); continue; }
    tally(actual.value === exp.value, t, `got ${actual.value.slice(0, 60)} want ${exp.value.slice(0, 60)}`);
  }
}
console.log(`${which}: pass=${stats.pass} fail=${stats.fail} translate=${(tTranslate / 1000).toFixed(1)}s total=${((performance.now() - t0) / 1000).toFixed(1)}s`);
for (const x of stats.examples) console.log("  FAIL", x);
```

### `probe-cql-execution.mjs`

```js
// Probe: cql-execution 3.3.2 evaluating stripped, typeless, provenance-free ELM JSON.
import { createRequire } from "node:module";
import { translate, PROFILES } from "./oracle.mjs";
const require = createRequire("/tmp/elmforge-exp/deps/package.json");
const cqlx = require("cql-execution");
const strip = (n) =>
  Array.isArray(n) ? n.map(strip)
  : n && typeof n === "object" ? Object.fromEntries(Object.entries(n).filter(([k]) => !["localId", "locator", "annotation", "resultTypeName", "resultTypeSpecifier"].includes(k)).map(([k, v]) => [k, strip(v)]))
  : n;
const common = `library Common version '1.0.0'\ndefine function Double(x Integer): x * 2`;
const main = `library Main version '1.0.0'\ninclude Common version '1.0.0' called C\ndefine "Four": C.Double(2)\ndefine "Q": 3 'mg' + 2 'g'\ndefine "D": @2012-01-01T10:00 + 1 day`;
const inc = new Map([["Common|1.0.0", common]]);
const mainElm = strip(translate(main, PROFILES.cliDefault, { includes: inc }).elm);
const commonElm = strip(translate(common, PROFILES.cliDefault).elm);
// (a) Unfiltered context, as the translator emits for a model-less Library
async function run(main, common, ctxName) {
  for (const e of [main, common]) for (const d of e.library.statements?.def ?? []) if (ctxName) d.context = ctxName;
  const lib = new cqlx.Library(main, new cqlx.Repository({ Common: common }));
  const one = { id: "p1", getId: () => "p1", findRecords: () => [], getDate: () => null }; // one dummy patient
  let done = false;
  const src = { currentPatient: async () => (done ? undefined : one), nextPatient: async () => ((done = true), undefined) };
  try {
    const res = await new cqlx.Executor(lib).exec(src);
    const vals = ctxName ? res.patientResults.p1 : res.unfilteredResults;
    return Object.fromEntries(Object.entries(vals).filter(([k]) => k !== "Patient").map(([k, v]) => [k, String(v)]));
  } catch (e) {
    return "THROW " + e.message.split("\n").find((l) => l.includes("Error Message")) ;
  }
}
console.log("unfiltered:", await run(structuredClone(mainElm), structuredClone(commonElm), null));
console.log("patient ctx:", await run(structuredClone(mainElm), structuredClone(commonElm), "Patient"));
```

### `probe-overloads-58.mjs`

```js
// Probe: v5.7.0 vs v5.8.0 on colliding System-only function overloads (#1889).
// Run: node probe-overloads-58.mjs ; CQL_PKG=cql58 node probe-overloads-58.mjs
import { translate, PROFILES } from "./oracle.mjs";
const cases = {
  sameBody: `library S version '1'
define function F(x Integer): x + 1
define function F(y Integer): y + 1
define "R": F(1)`,
  differentBody: `library D version '1'
define function F(x Integer): x + 1
define function F(x Integer): x + 2
define "R": F(1)`,
  distinctTypes: `library T version '1'
define function F(x Integer): x + 1
define function F(x Decimal): x + 1.0
define "R": F(1)`,
};
for (const [name, cql] of Object.entries(cases)) {
  const r = translate(cql, PROFILES.efficacy);
  const fns = r.elm.library.statements.def.filter((d) => d.type === "FunctionDef");
  console.log(r.info.translatorVersion, name, "ok:", r.ok, "FunctionDefs:", fns.length,
    "errors:", r.errors.map((e) => e.message.slice(0, 90)));
}
const d = translate(cases.differentBody, PROFILES.npmDefault);
console.log("kept body:", JSON.stringify(d.elm.library.statements.def.find((x) => x.type === "FunctionDef").expression.operand[1].value),
  "warnings:", d.exceptions.map((e) => `${e.severity}: ${e.message}`));
```

### `probe-determinism.mjs`

```js
// Probe: is translator output byte-identical across runs (same process and fresh process)?
import fs from "node:fs";
import { createHash } from "node:crypto";
import { translate, PROFILES } from "./oracle.mjs";
import { loadSuite, wrapFile } from "./suite.mjs";
const f = loadSuite().find((x) => x.name === "CqlIntervalOperatorsTest");
const src = wrapFile(f.name, f.tests.filter((t) => !t.skip && t.invalid !== "semantic"));
const h = (s) => createHash("sha256").update(s).digest("hex").slice(0, 16);
const a = translate(src, PROFILES.efficacy).json, b = translate(src, PROFILES.efficacy).json;
console.log("same-process identical:", a === b, h(a));
```

## Sources

Reference Translator and engine source at `6ce7dfc` (tag `v5.7.0`, = npm `gitHead` of `@cqframework/cql@5.7.0`, = `references.toml` pin):

- [LibraryManager.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryManager.kt
- [LibraryBuilder.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt
- [CqlCompilerOptions.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/CqlCompilerOptions.kt
- [CompilerOptions.kt] (reads `CqlToElmInfo`): https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/CompilerOptions.kt
- [OperatorEntry.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/OperatorEntry.kt
- [CqlPreprocessorElmCommonVisitor.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/preprocessor/CqlPreprocessorElmCommonVisitor.kt
- [LibrarySourceProvider.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibrarySourceProvider.kt
- [DefaultLibrarySourceLoader.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/DefaultLibrarySourceLoader.kt
- [LibrarySourceProviderJs.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/jsMain/kotlin/org/cqframework/cql/cql2elm/LibrarySourceProviderJs.kt
- [ModelInfoProviderJs.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/jsMain/kotlin/org/cqframework/cql/cql2elm/ModelInfoProviderJs.kt
- [UcumServiceJs.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/jsMain/kotlin/org/cqframework/cql/cql2elm/ucum/UcumServiceJs.kt
- [UcumService.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/ucum/UcumService.kt
- [DefaultElmLibraryReaderProvider.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/elm/src/commonMain/kotlin/org/cqframework/cql/elm/serializing/DefaultElmLibraryReaderProvider.kt
- [cql-to-elm-cli Main.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm-cli/src/main/kotlin/org/cqframework/cql/cql2elm/cli/Main.kt
- [CqlEngine.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/execution/CqlEngine.kt
- [Environment.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/execution/Environment.kt
- [engine runtime] (UCUM use): https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/runtime/UnitConversionHelper.kt, https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/elm/executing/MultiplyEvaluator.kt
- [playground/cql/cql-to-elm.ts]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/playground/cql/cql-to-elm.ts ; [playground/cql/cql-engine.ts]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/playground/cql/cql-engine.ts ; playground/cql/cql-value.ts (value conversion pattern used by the comparator): https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/playground/cql/cql-value.ts
- [npm-cql/package.json] and README: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/npm-cql/package.json, https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/npm-cql/README.md
- [LICENSE] (Apache-2.0): https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/LICENSE

v5.8.0:

- [v5.8.0 release]: https://github.com/cqframework/clinical_quality_language/releases/tag/v5.8.0 (published 2026-11-25; npm gitHead e31ffe807f4cf074f067eef031727e282b8677c8)
- [compare]: https://github.com/cqframework/clinical_quality_language/compare/v5.7.0...v5.8.0
- [FunctionOverloadReconciler.kt @ v5.8.0]: https://github.com/cqframework/clinical_quality_language/blob/e31ffe807f4cf074f067eef031727e282b8677c8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/FunctionOverloadReconciler.kt ; PR https://github.com/cqframework/clinical_quality_language/pull/1889

cql-tests-runner at `3698c34` (reference only):

- [test-loader.ts]: https://github.com/cqframework/cql-tests-runner/blob/3698c3433bfd228d9a8966e71bef6b33dd0a75b4/src/loaders/test-loader.ts
- [build-cql-command.ts]: https://github.com/cqframework/cql-tests-runner/blob/3698c3433bfd228d9a8966e71bef6b33dd0a75b4/src/commands/build-cql-command.ts
- [run-test-core.ts]: https://github.com/cqframework/cql-tests-runner/blob/3698c3433bfd228d9a8966e71bef6b33dd0a75b4/src/shared/run-test-core.ts

Other:

- `cql-execution@3.3.2` installed artifact (npm gitHead 1991335e7ad490a8db88a05dd7f03dc3eecbda6d, https://github.com/cqframework/cql-execution): `lib/runtime/repository.js`, `lib/runtime/executor.js` (45–55), `lib/runtime/context.js` (437–450), `lib/elm/reusable.js` (55–68).
- cqframework/cql-tests `0a8f7d32809cd1b8f595b89e415bcfc855913b28` (Apache-2.0), local copy under `spec/tests/cql-tests/`.
- Efficacy research: https://github.com/mgramigna/efficacy/blob/research/elm-for-conformance-suite/docs/research/elm-for-conformance-suite.md
- Elmforge #2 findings: https://github.com/mgramigna/elmforge/blob/research/translator-options-elm-json-shape/docs/research/translator-options-elm-json-shape.md ; #10 findings: https://github.com/mgramigna/elmforge/blob/research/translator-spec-deviations/docs/research/translator-spec-deviations.md
- Repo files: `tools/spec/sources.json`, `tools/spec/build.ts`, `tools/check.sh`, `.github/workflows/ci.yml`, `.gitignore`, `THIRD_PARTY_NOTICES.md`, `references.toml`.

[LibraryManager.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryManager.kt
[LibraryBuilder.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibraryBuilder.kt
[CqlCompilerOptions.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/CqlCompilerOptions.kt
[OperatorEntry.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/model/OperatorEntry.kt
[CqlPreprocessorElmCommonVisitor.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/preprocessor/CqlPreprocessorElmCommonVisitor.kt
[LibrarySourceProvider.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/LibrarySourceProvider.kt
[LibrarySourceProviderJs.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/jsMain/kotlin/org/cqframework/cql/cql2elm/LibrarySourceProviderJs.kt
[ModelInfoProviderJs.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/jsMain/kotlin/org/cqframework/cql/cql2elm/ModelInfoProviderJs.kt
[UcumServiceJs.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/jsMain/kotlin/org/cqframework/cql/cql2elm/ucum/UcumServiceJs.kt
[UcumService.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/ucum/UcumService.kt
[cql-to-elm-cli Main.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/cql-to-elm-cli/src/main/kotlin/org/cqframework/cql/cql2elm/cli/Main.kt
[CqlEngine.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/execution/CqlEngine.kt
[Environment.kt]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/execution/Environment.kt
[engine runtime]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/engine/src/commonMain/kotlin/org/opencds/cqf/cql/engine/runtime/UnitConversionHelper.kt
[playground/cql/cql-to-elm.ts]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/playground/cql/cql-to-elm.ts
[playground/cql/cql-engine.ts]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/playground/cql/cql-engine.ts
[npm-cql/package.json]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/npm-cql/package.json
[LICENSE]: https://github.com/cqframework/clinical_quality_language/blob/6ce7dfc524554ecdc5d80a6b8bb14927e3de6ca8/LICENSE
[v5.8.0 release]: https://github.com/cqframework/clinical_quality_language/releases/tag/v5.8.0
[compare]: https://github.com/cqframework/clinical_quality_language/compare/v5.7.0...v5.8.0
[FunctionOverloadReconciler.kt @ v5.8.0]: https://github.com/cqframework/clinical_quality_language/blob/e31ffe807f4cf074f067eef031727e282b8677c8/cql-to-elm/src/commonMain/kotlin/org/cqframework/cql/cql2elm/FunctionOverloadReconciler.kt
[test-loader.ts]: https://github.com/cqframework/cql-tests-runner/blob/3698c3433bfd228d9a8966e71bef6b33dd0a75b4/src/loaders/test-loader.ts
[build-cql-command.ts]: https://github.com/cqframework/cql-tests-runner/blob/3698c3433bfd228d9a8966e71bef6b33dd0a75b4/src/commands/build-cql-command.ts
[run-test-core.ts]: https://github.com/cqframework/cql-tests-runner/blob/3698c3433bfd228d9a8966e71bef6b33dd0a75b4/src/shared/run-test-core.ts
