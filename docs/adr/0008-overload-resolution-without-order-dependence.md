# Overload resolution: the translator's scoring, without order dependence

The CQL 1.5.3 spec contradicts itself on overload resolution: Function Resolution says "fewest required conversions", while Conversion Precedence ranks ten conversion kinds, picks the "least converting overall" path, and breaks ties by type category. Elmforge follows the second reading the way the Reference Translator does: it sums per-operand conversion scores (Exact 0, Subtype 1, Compatible 2, Cast 3, simple conversion 4, class conversion 5, then the promotion and demotion kinds), and breaks ties with summed type-category precedence. A remaining tie is an ambiguity error. Unlike the translator, resolution is a pure function of the System Catalog, the in-scope declarations, and the argument types. Generic instantiations are never cached into the operator table, and a type parameter's binding never depends on operand order.

## Rules

- **Reference for comparison:** the translator's output for the first such call in a fresh Library. Anything that still differs is a Deviation.
- **Binding `T`:** an `Any`-typed operand, such as an untyped `null`, never binds `T` while another operand has a concrete type. `T` is the single type that every concrete operand reaches with the lowest score. `Any` operands get `As T`. `T` is `Any` only when no concrete operand exists. The one exception is `Coalesce`, whose spec entry says the static type of the first argument determines the result: it binds `T` from its first operand alone, so `Coalesce(null, 1)` is `Any`, as the translator and the Conformance Suite also have it. Type-parameter constraints (`class`, `tuple`, `choice`, `value`) are checked when `T` binds, and `value` rejects `Any`.
- **Choice arguments:** if every member is a subtype of the parameter, the argument scores as Subtype and needs no node. If only some members equal or subtype the parameter, it scores as Cast and gets `As`. Two Cast-tier candidates that tie are ambiguous, never silently bound. `choice = choice` binds `Equal<H: choice>` to the flattened union of both choice types.
- **Point or collection operators:** `includes`, `included in` and their `properly` variants, and the `in` and `contains` family, try both the point form and the collection form, then keep the lower score, then the lower type precedence. A remaining tie is an error.
- **Promotion:** list promotion and demotion are never candidates. Interval promotion is forced only for `same or before` and `same or after`, as the spec says. The translator also forces promotion for `before`/`after`; Elmforge does not.
- **Common type** (list selectors, `if`/`case`, interval bounds, generic operands): computed over all operands at once. Supertypes absorb subtypes and `Any`. Otherwise the type every operand reaches with the cheapest implicit conversion wins. If neither works, `if`/`case` produce a Choice with the 2.0 warning 003-10000, list selectors produce a list of a Choice, and intervals and generic calls are errors. `union`, `intersect` and `except` take the Choice of their inputs, as the spec says.
- **Unqualified names:** calls try local overloads first and then System. A local function that shadows a better System match keeps the binding and gets a warning. Unqualified type names are looked up in every used model, which in CQL 2.0 includes each included Library that declares types, and the implicit System model never makes a name ambiguous.

## Considered options

- **Literal "fewest conversions":** this makes the spec's own `Interval[1, null] properly includes null` example ambiguous, and it has no oracle.
- **Lexicographic comparison, worst conversion first:** cleaner, but it disagrees with the translator with no spec basis, so every case where they differ would be a Deviation.
- **Copying the translator's instantiation cache and first-operand binding:** this makes ELM and static result types depend on definition order and operand order (#1856, #1137, `Coalesce(null, 1)`), which [ADR 0001](0001-divergence-from-reference-translator.md) forbids. `Coalesce` keeps first-operand binding only because its spec entry requires it.

## Consequences

- The System Catalog is a checked-in declarative signature file, turned into static Rust tables by an in-house generator with checked-in output. It is seeded from the translator's `SystemLibraryHelper.kt`. A test compares it with the translator's catalog, and every difference must cite a Deviation.
- The Deviation registry gains entries for: symmetric `T` binding, the #1872 choice ambiguity, #1831 sibling-profile choices, `choice = choice`, no forced promotion on `before`/`after`, `Long`→`Quantity`, #1388, the element type of mixed-type list selectors, the 003-10000 warning, and rejecting mixed-type interval bounds.
- The decisions are recorded on [Type system and overload resolution design](https://github.com/mgramigna/elmforge/issues/16).
