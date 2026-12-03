library ContextPatient

using FHIR version '4.0.1'

define Unfiltered: 1

context Patient

define Subject: Patient

define FromUnfiltered: Unfiltered

define function F(x Integer): x

context Unfiltered

define Again: Unfiltered

context Patient

define More: Subject.active

context FHIR.Practitioner

define Who: Practitioner.name
