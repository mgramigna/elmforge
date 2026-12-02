library ModelCastUnrelated

using FHIR version '4.0.1'

define function F(patient FHIR.Patient): patient as FHIR.Observation
