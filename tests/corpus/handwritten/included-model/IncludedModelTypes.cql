library IncludedModelTypes

using FHIR version '4.0.1'

define Nothing: null as FHIR.Patient

define function IsPatient(resource FHIR.Resource): resource is FHIR.Patient
