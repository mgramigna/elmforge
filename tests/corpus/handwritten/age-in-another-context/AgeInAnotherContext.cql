library AgeInAnotherContext

using FHIR version '4.0.1'

context Patient

define A: 1

context Practitioner

define B: AgeInYears()
