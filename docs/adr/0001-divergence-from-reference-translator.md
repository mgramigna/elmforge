# Fix Reference Translator bugs; match it only on shape

Elmforge exists to be a spec-compliant alternative to a Reference Translator that has known bugs, yet its ELM JSON must stay usable by engines built against the translator's output. So the CQL 1.5.3 spec decides **what is accepted and what the ELM means**, and the Reference Translator decides **how equivalent ELM is spelled** and anything the spec leaves undefined. Every place Elmforge departs from the translator is a recorded **Deviation**; anything unrecorded must match the translator. Known translator bugs are fixed, never reproduced, and there is no bug-compatibility mode: consumer compatibility never justifies wrong semantics, and anyone who needs byte-identical output can run the translator.

## Rules

- **Accepts invalid CQL** → Elmforge reports an error.
- **Rejects valid CQL** → Elmforge accepts it, spelling the ELM the way the translator spells analogous constructs.
- **Emits semantically wrong ELM** → Elmforge emits spec-correct ELM.
- **Equivalent ELM, different shape** → Elmforge matches the translator (e.g. `Not(Equal)`, `Negate(Literal "2147483648")`, `Take` with `Coalesce`).
- **Spec silent or no oracle** → Elmforge chooses an answer and records it.
- **Tiebreak:** explicit spec text, then the Conformance Suite, then the translator. Where sources at one level contradict each other or the spec is ambiguous, take the more lenient safe option.
- **Grammar:** the HL7 1.5.3 grammar is normative. Elmforge rejects exactly what it rejects (better messages allowed) and takes operator precedence from it, not from spec Table 3-F.
- **Emission:** definitions in source order; a definition's ELM never depends on definition order or on its neighbours; no ELM nodes for failed definitions.

## Recording and testing

Each Deviation is an entry in a machine-readable registry in the repo: kind, spec citation, upstream link if any, and expected Elmforge behaviour. A Differential Test covered by an entry asserts Elmforge's expected result *and* that the translator still deviates, so an upstream fix fails the test and forces the entry's removal. Findings are documented and never reported upstream on the maintainer's behalf.

## Consequences

- The case-by-case decisions are recorded on [Policy for diverging from the Reference Translator](https://github.com/mgramigna/elmforge/issues/11); the registry is seeded from them.
- Out-of-range literal and Date/Time component checks are compile-time errors, so they are in scope; `-2147483648` stays valid.
- Tuple `=`/`~` across differing tuple types compiles (spec text) although the Conformance Suite expects an error; that suite case is a Deviation.
