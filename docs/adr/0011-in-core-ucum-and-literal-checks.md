# UCUM is validated in the core; compile-time value checks are Literal Checks

The spec requires a Quantity's unit to be "a valid UCUM unit or CQL temporal keyword" in the case-sensitive form, and gives value ranges for Long, Decimal, Date, DateTime, and Time. The Reference Translator has no UCUM code of its own. It calls whatever `UcumService` the host supplies (`org.fhir.ucum` on the JVM, none on JS, `@lhncbc/ucum-lhc` 8.0.1 in our Oracle), so which units it accepts depends on the host. It also range-checks almost no literals. Elmforge validates units **in the pure core**, against UCUM 2.2 tables generated from `ucum-essence.xml` by its own validator, so the same Library gets the same diagnostics on every host and on `wasm32`. Value checks are **Literal Checks**: they judge a literal as written and never evaluate a call or an operator.

## UCUM

- **Where it runs:** on the unit of every Quantity literal, including both terms of a Ratio literal, and on the target of `convert … to '<unit>'`. Calendar-duration keywords, bare or quoted, singular or plural, are matched exactly (`'Year'` is a unit error) and never reach UCUM. Units inside Strings (`Quantity { unit: 'foo' }`, `ToQuantity('5 foo')`) are not checked.
- **What it checks:** the case-sensitive UCUM 2.2 grammar (integer factors, non-empty 7-bit ASCII annotations, no whitespace, `^`, or `µ`), prefixes only on metric units, and the §22.1 rule that a special unit (`Cel`, `[pH]`, `dB[SPL]`) takes part in no product, quotient, or power. It also reports whether the unit contains an arbitrary unit. There is no case-insensitive form and no conversion, which stays the engine's job.
- **Diagnostics:** `unit/invalid` (error, on the unit's span) and `unit/arbitrary` (a warning on a literal with an arbitrary unit such as `[IU]`, under both Language Versions, as the translator does).
- **Shape:** a private `unit` module in `elmforge` exposing `unit::check(&str) -> Result<UnitInfo, UnitError>`.
- **Tables:** `tools/ucum-gen` downloads `ucum-essence.xml` 2.2 (revision date 2024-06-17, `ucum-org/ucum` commit `ef214f6`) into `.cache/`, checked by sha256, and writes the prefix and unit tables (code plus metric, special, and arbitrary flags) to a committed generated file. The XML itself is not committed. `tools/check.sh` runs the generator with `--check`, as for `elm-gen`. The UCUM copyright and licence notice goes in `THIRD_PARTY_NOTICES.md`. Bumping the essence version is a reviewed change of its own.
- **Tests:** the validation section of the official UCUM functional tests, pinned and downloaded like the Conformance Suite and run when the cache exists, plus corpus Differential Tests against the Oracle.

## Literal Checks

A check applies to the literal token, with the existing exemption for the operand of a negation (`-2147483648`, `-9223372036854775808L`). Selectors with literal arguments (`DateTime(10000, 1, 1)`, `Time(25, 0, 0)`) and operators with literal operands (`@2014 + 1 'a'`, `@2014 + 1 'mg'`) are left to the engine. A range the spec calls a minimum is not an error. The literal's text goes into ELM unchanged, with a portability warning.

| Check | Result | Slice | Planned Deviation |
| --- | --- | --- | --- |
| Long literal above 2⁶³−1 | error `literal/out-of-range` | #59 | `long-literal-out-of-range` (translator) |
| Decimal beyond precision 28 or scale 8, including Quantity and Ratio values | accept, warning `literal/beyond-required-range` | #59 | Conformance Suite, `rejects-valid`: `DecimalTenthStep`, `DecimalPosTenthStep`, `DecimalNegTenthStep`, `Decimal10Pow28`, `DecimalPos10Pow28`, `DecimalNeg10Pow28` |
| Invalid UCUM unit | error `unit/invalid` | #59 | `quantity-unit-surrounding-whitespace` and `quantity-unit-invalid-in-ucum` (translator), see below |
| Arbitrary UCUM unit | warning `unit/arbitrary` | #59 | none |
| Ratio literal | no checks beyond its two Quantities (zero denominators and calendar units are accepted) | #59 | none |
| Year `0000` in a Date or DateTime literal | accept, warning `literal/beyond-required-range` | #60 | none |
| Month or day `00`, a day the month lacks, minute or second `60`, hour `24` | error `literal/out-of-range` | #60 | `date-time-literal-component-out-of-range` and `time-literal-hour-24` (translator); `time-literal-out-of-range-marked-semantic` (Conformance Suite) |
| Timezone offset outside −13:00..+14:00, or offset minutes above 59 | error `literal/out-of-range` | #60 | `timezone-offset-out-of-range` (translator) |
| More than three fractional-second digits | accept, truncate to milliseconds as the translator does, warning `literal/precision-truncated` | #60 | none |
| Selector with out-of-range literal arguments | not checked | #60 | Conformance Suite, `rejects-valid`: `DateTimeUpperBoundExcept`, `DateTimeLowerBoundExcept` |

The `departs_from = ["translator"]` unit Deviations cover the Oracle's UCUM service, which is part of the translator pin. That service strips surrounding whitespace before checking (`' mg'`) but emits the unit unchanged. It also accepts units that UCUM 2.2 rejects, such as a prefix on a non-metric unit (`k[in_i]`) and an empty annotation (`{}`). An entry is registered when the corpus first gains a case it covers.

## Considered Options

- **A host-supplied unit service**, like the Resolver (ADR 0003): this is the translator's model, and it makes acceptance depend on the host. Model Infos and Libraries are external data that change independently of the compiler. UCUM is a fixed standard that changes rarely.
- **No unit validation at compile time:** this contradicts the spec's "must be a valid UCUM unit".
- **A UCUM crate:** `octofhir-ucum` 0.9.3 (Apache-2.0, about 174 KB of wasm, four transitive dependencies, frequent releases) and `ucum-units` 0.1.0 (MIT, about 108 KB, one release, accepts `Cel/h` and `B2`) both build for `wasm32`. Validation needs only the grammar and a small table, and owning it keeps the dependency tree empty and the rules exact.
- **Embedding the unmodified XML and parsing it at run time:** this is the strictest reading of the UCUM licence, which forbids derivative works. We judged a lookup table of codes and flags to be interoperation with UCUM, as `ucum-lhc` and both crates do. Committed tables are smaller, need no parsing at run time, and an essence bump shows up as a reviewable diff.
- **`build.rs` codegen:** this adds an XML build dependency to every build and hides the output. It also ships the same derived table as committed codegen.
- **Range-checking selectors and constant operands:** this needs constant folding, and the spec defines their failures as run-time errors.
- **Rejecting Decimal and year literals beyond the spec's minimum ranges:** this contradicts the 1.5.3 Decimal note ("may support more precise values"), the "minimum required" year range in Table 5-H, and the suite's own `QuantityFractionalTooBig`.

## Consequences

- A literal that doesn't exist in ISO 8601 (`@2014-02-30`) is rejected, as the translator does. Table 5-H's day rollover applies to arithmetic and selectors, not to literals.
- An Integer-looking Quantity value (`2147483648 'mg'`) is a Decimal, so it is not range-checked as an Integer.
- `convert … to 'days'` is emitted with the translator's UCUM spelling (`'d'`). That is shape, not a check.
- The case-by-case decisions are recorded on [UCUM validation and compile-time value checks](https://github.com/mgramigna/elmforge/issues/58).
