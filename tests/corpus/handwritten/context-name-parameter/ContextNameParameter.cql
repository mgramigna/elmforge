library ContextNameParameter

using FHIR version '4.0.1'

parameter Patient FHIR.Patient

context Patient

define A: Patient.active
