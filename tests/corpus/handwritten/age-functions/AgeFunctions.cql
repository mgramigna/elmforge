library AgeFunctions

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

context Patient

define Years: AgeInYears()
define Months: AgeInMonths()
define Weeks: AgeInWeeks()
define Days: AgeInDays()
define Hours: AgeInHours()
define Minutes: AgeInMinutes()
define Seconds: AgeInSeconds()

define YearsAtDate: AgeInYearsAt(@2020-01-01)
define YearsAtDateTime: AgeInYearsAt(@2020-01-01T00:00)
define MonthsAt: AgeInMonthsAt(@2020-01-01)
define WeeksAt: AgeInWeeksAt(@2020-01-01T)
define DaysAt: AgeInDaysAt(Today())
define HoursAt: AgeInHoursAt(Now())
define MinutesAt: AgeInMinutesAt(Now())
define SecondsAt: AgeInSecondsAt(Now())
define YearsAtConverted: AgeInYearsAt(Patient.birthDate)
define YearsAtConvertedTime: AgeInYearsAt(Patient.deceased as FHIR.dateTime)

define CalculatedYears: CalculateAgeInYears(@2020-01-01)
define CalculatedYearsTime: CalculateAgeInYears(@2020-01-01T)
define CalculatedConverted: CalculateAgeInDays(Patient.birthDate)
define CalculatedHours: CalculateAgeInHours(@2020-01-01T00)
define CalculatedYearsAt: CalculateAgeInYearsAt(@2020-01-01, @2021-01-01)
define CalculatedYearsAtMixed: CalculateAgeInYearsAt(@2020-01-01, @2021-01-01T)
define CalculatedMonthsAtNull: CalculateAgeInMonthsAt(@2020-01-01, null)
define CalculatedSecondsAt: CalculateAgeInSecondsAt(@2020-01-01T00, Now())

define function InFunction(limit Integer): AgeInYears() >= limit

context Unfiltered

define Calculated: CalculateAgeInYears(@2020-01-01)
