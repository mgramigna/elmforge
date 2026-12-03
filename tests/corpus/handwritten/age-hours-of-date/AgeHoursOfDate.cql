library AgeHoursOfDate

using FHIR version '4.0.1'

context Patient

define At: AgeInHoursAt(@2020-01-01)
define Calculated: CalculateAgeInMinutes(@2020-01-01)
define CalculatedAt: CalculateAgeInSecondsAt(@2020-01-01, @2021-01-01)
