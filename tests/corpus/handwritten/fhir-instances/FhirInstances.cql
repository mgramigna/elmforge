library FhirInstances

using FHIR version '4.0.1'

define Simple: FHIR.string { value: 'a' }

define Inherited: FHIR.id { id: 'a', value: 'b' }

define Nested:
  FHIR.Patient {
    id: FHIR.id { value: 'a' },
    name: {
      FHIR.HumanName { family: FHIR.string { value: 'b' }, given: { FHIR.string { value: 'c' } } }
    }
  }

define Unqualified: CodeableConcept { coding: { Coding { code: code { value: 'a' } } } }

define Backbone: FHIR.Patient.Contact { gender: FHIR.AdministrativeGender { value: 'male' } }

define ChoiceElement: FHIR.Patient { deceased: FHIR.boolean { value: true } }

define ChoiceElementNull: FHIR.Patient { deceased: null }

define Null: FHIR.Patient { active: null, name: null }

define Converted: FHIR.decimal { value: 1 }

define function FromElement(observation FHIR.Observation):
  FHIR.Observation { value: observation.value, status: observation.status }

// `Age` is a `Quantity`, which is one of the alternatives.
define function Subtype(age FHIR.Age): FHIR.Observation { value: age }

define Empty: FHIR.Patient { : }

define Access: FHIR.Patient { active: FHIR.boolean { value: true } }.active.value
