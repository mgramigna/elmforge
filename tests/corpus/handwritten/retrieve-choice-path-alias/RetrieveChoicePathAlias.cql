library RetrieveChoicePathAlias version '1.0.0'

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

codesystem "RxNorm": 'http://www.nlm.nih.gov/research/umls/rxnorm'
valueset "Drugs": 'http://example.org/ValueSet/drugs'
code "Aspirin": '1191' from "RxNorm"
concept "Painkillers": { "Aspirin" }

context Patient

// The terminology refers to aliases that the expansion uses too.
define "First": [Encounter] MR return [MedicationRequest: MR.type]
define "Second": [Encounter] M return [MedicationRequest: First(M.type)]
define "Both": from [Encounter] M, [Condition] MR
  return [MedicationRequest: Coalesce(First(M.type), MR.code)]
