# Retrieves match the translator's shape, with strictness taken from Model Info

A retrieve's meaning depends on Model Info, which the CQL spec leaves outside its normative core. The Reference Translator fills that gap with warnings and fallbacks: at v5.7.0 it emits a retrieve even when the terminology comparison cannot be typed. Published measures rely on this. `MATGlobalCommonFunctionsFHIR4`, which 23 of the 38 Libraries in `ecqm-content-r4-2021` include, contains `[Provenance: target in resource.id]`. Elmforge rejects every invalid Library and emits no ELM for it ([ADR 0007](0007-diagnostics-outside-elm-no-elm-on-error.md)), so it must decide which of these are invalid. It matches the translator's `Retrieve` shape, rejects filters that filter on nothing, and lets the Model Info decide whether an untypeable comparison is an error.

## Rules

- **Fields.** `dataType`, `templateId`, `codeProperty`, `codeComparator`, `codes`, and `context`, as the translator fills them. Elmforge never emits `idProperty`, `contextProperty`, `valueSetProperty`, `includedIn`, or the `date*` fields, and its `include`, `codeFilter`, `dateFilter`, and `otherFilter` lists are empty.
- **Comparator.** An explicit comparator wins. Otherwise it is `in` for a value set, code system, or list, and `~` for anything else, as the translator does at compatibility level 1.5.
- **CQL 2.0 comparators.** Under 2.0, `contains`, `~in`, and `~contains` are explicit comparators too. Without one, a code path that is a value set or code system compares any terminology that is not one by `~contains`, the spec's direct-reference negation pattern; in a choice-valued path only that alternative does. Under 1.5 these are version Diagnostics ([ADR 0010](0010-host-chosen-language-version-gate.md)). A value set or code system terminology on such a path, with no comparator, stays unsupported under both versions. The translator infers `contains` here and rejects it, so 2.0 has no Oracle ([#129](https://github.com/mgramigna/elmforge/issues/129)).
- **No code path.** A terminology filter whose code path doesn't exist on the type, or that names no path on a type with no primary code path, is an error. The translator warns, so both are `accepts-invalid` Deviations.
- **No matching comparison.** When the path exists but its type and the terminology's have no matching comparison, the Model Info's `strictRetrieveTyping` decides. If it is true, the result is an error. Otherwise, as in FHIR 4.0.1, it is a warning, and Elmforge emits the translator's fallback ELM.
- **Lists of codes.** ELM defines `codes` as a `List<Code>`, so a `List<Code>` target is emitted directly, with `in`. A list of Concepts is flattened to its codes. The fallback never wraps a list in `ToList`. The translator emits a list of lists for the first and the Concepts themselves for the second, so both are `wrong-elm` Deviations.
- **Choice-valued code paths.** Without an explicit comparator, the retrieve becomes a `Union` of one retrieve per alternative. The translator's special case is matched exactly: with FHIRHelpers included, a `Reference` alternative on `MedicationRequest`, `MedicationAdministration`, `MedicationDispense`, or `MedicationStatement` becomes a query `with [Medication]`. The spec says nothing here, so the translator decides ([ADR 0001](0001-divergence-from-reference-translator.md)). The rule lives in a small named table, so a Model Info-driven rule can replace it.
- **Related context.** `context` is the bare reference the Library names, as the translator emits it. A list-valued context, which the spec forbids, and a class type with no `ContextInfo` are errors. The translator accepts both, so they are `accepts-invalid` Deviations.

## Considered Options

- **An id-valued `context`.** [Model Info ingestion and library resolution](https://github.com/mgramigna/elmforge/issues/15) chose this, and this ADR reverses it.
  - For it: the XSD says the expression "evaluates to the instance id", and the spec's example ELM uses a `Property`.
  - Against it: the translator's engine takes the context's *type* from the evaluated resource, and an id no longer carries that type. The feature is trial-use in CQL 1.5. The spec prose also lets the expression return a class instance, with the id attribute found from model information.
- **An error for every unresolved comparison.** This is the strictest reading, but it rejects measures that have shipped, and `strictRetrieveTyping` exists to make that choice per model.
- **Filling the optional property fields from Model Info.** They are optional, and filling them breaks shape agreement with the translator on every retrieve.

## Consequences

- Deviations are registered when the corpus first gains a case they cover. Check each spec citation against CQL 1.5.3 first, because the prose was read from the 2.0.0 publication.
- All contexts are in scope: those the Model Info declares, `Unfiltered`, and the spec's rules for references between contexts.
- The decisions are recorded on [Retrieve emission](https://github.com/mgramigna/elmforge/issues/85).
