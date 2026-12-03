library AgeArguments

using FHIR version '4.0.1'

context Patient

define A: AgeInYears(1)
define B: AgeInYearsAt('a')
define C: AgeInYearsAt(null)
define D: CalculateAgeInYears(null)
