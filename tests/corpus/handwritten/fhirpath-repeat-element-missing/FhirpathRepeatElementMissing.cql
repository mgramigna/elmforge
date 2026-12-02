library FhirpathRepeatElementMissing

using FHIR version '4.0.1'

define function Repeat(patient FHIR.Patient): patient.name.repeat(period)
