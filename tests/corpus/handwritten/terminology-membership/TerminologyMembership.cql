library TerminologyMembership

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

codesystem CS: 'urn:cs'

valueset VS: 'urn:vs'

code C: 'c' from CS

parameter O FHIR.Observation

parameter Visit FHIR.Encounter

parameter VSP System.ValueSet

define String: 'c' in VS

define "Code": C in VS

define Coding: Visit.class in VS

define "Concept": O.code in VS

define Concepts: Visit.type in VS

define "Choice": O.value in VS

define InParameter: C in VSP

define InSystem: O.code in CS

define AnyInSystem: Visit.type in CS

define Codes: { C } in CS

define EquivalentCode: Visit.class ~ C

define EquivalentConcept: O.code ~ C

define Equal: C = C
