# Changelog

## v0.2.0

This release adds experimental support for CQL 2.0. CQL 1.5.3 is still the default; pass `--language-version 2.0` (or set `Options::language_version`) to opt in for a whole compile:

```sh
elmforge compile --language-version 2.0 --lib-path cql/ --out-dir elm/ cql/MyMeasure.cql
```

### Experimental: CQL 2.0

- **Operators and methods:** `Slice`, `MatchesFull`, `Round` and `Comparable` on Quantities, and `repeatAll`. `select` now keeps duplicates under 2.0.
- **Equivalent membership:** `~in` and `~contains` on lists, value sets and code systems, and `contains`, `~in` and `~contains` as Retrieve comparators.
- **Set operators:** `union`, `intersect` and `except` with `all` or `all ordered`.
- **Empty forms:** `concept K: {}`, `Concept {}` and the `Tuple {}` type.
- **Model references:** `using` with a namespace, a `called` alias, or both.
- **Parameters:** `include … bind { … }` sets an included Library's parameters, and `@constraint` tags declare parameter constraints.
- **Directives:** `#DefaultComparisonPrecision`, including policies that reach included Libraries.
- **Declared models:** `define type`, `define context` and `define conversion`, usable from the Libraries that include them.

What experimental means here:

- The Reference Translator has no 2.0 mode to compare with, so 2.0 ELM is checked against expectations written from the specification. Where the specification is unclear, Elmforge picks a reading and documents it. Those choices may change.
- Engine support is limited. All 27 Conformance Suite cases introduced in 2.0 compile, but only 8 give the expected result on `@cqframework/cql` 5.7.0.
- Some 2.0 constructs are not supported yet. They get an `unsupported` Diagnostic and no ELM.

See [CQL 2.0 conformance](https://github.com/mgramigna/elmforge/blob/v0.2.0/README.md#cql-20-conformance) for the details of each feature, the readings and the unsupported constructs.

### Changes that also affect CQL 1.5

- A Model Info class that extends a System class, such as `System.Quantity`, now inherits its elements.
- A Library that includes another version of its own name now compiles instead of reporting a false include cycle.
- 2.0 syntax and functions used in a 1.5 compile get a `version/required` Diagnostic that says how to turn on 2.0.

### Breaking changes to the Rust API

- `ModelInfoRequest` and `ModelDependency` have a new `namespace` field.
- `Compilation` has new `included` and `unchanged` fields: the ELM of included Libraries that a precision policy changes, and the names of the other included Libraries.
