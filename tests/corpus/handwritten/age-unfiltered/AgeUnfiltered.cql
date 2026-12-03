library AgeUnfiltered

using FHIR version '4.0.1'

context Patient

define A: 1

context Unfiltered

define B: AgeInYears()
