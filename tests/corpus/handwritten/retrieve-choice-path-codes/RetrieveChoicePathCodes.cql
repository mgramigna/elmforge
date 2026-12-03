library RetrieveChoicePathCodes version '1.0.0'

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

codesystem "RxNorm": 'http://www.nlm.nih.gov/research/umls/rxnorm'
valueset "Drugs": 'http://example.org/ValueSet/drugs'
code "Aspirin": '1191' from "RxNorm"
concept "Painkillers": { "Aspirin" }

context Patient

// The code of a Medication is compared with a list of codes as Concepts.
define D: [MedicationRequest: { "Aspirin" }]
