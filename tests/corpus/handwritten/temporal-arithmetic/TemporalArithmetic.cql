library TemporalArithmetic version '1.0.0'

define "DatePlusYears": @2014-02-03 + 2 years
define "DateMinusWeeks": @2014-02-03 - 3 weeks
define "DateTimePlusQuotedUnit": @2014-02-03T04:05 + 90 'min'
define "DateTimeMinusDecimal": @2014-02-03T04:05 - 1.5 days
define "TimePlusHours": @T22:00 + 3 hours
define "TimeMinusMilliseconds": @T00:00:00.000 - 1 millisecond
define "Chained": @2014 + 1 year - 2 months
define "NonCalendarUnit": @2014 + 1 'mg'
define "DurationDays": days between @2014-01-01 and @2014-03-01
define "DurationIn": duration in months between @2014-01-31T00:00 and @2014-02-28T00:00
define "DurationMixed": hours between @2014-01-01 and @2014-01-02T12:00
define "DurationTime": minutes between @T10:00 and @T11:30
define "DurationWeeks": weeks between @2014-01-01 and @2014-02-01
define "DifferenceYears": difference in years between @2011-12-31 and @2012-01-01
define "DifferenceTime": difference in seconds between @T10:00:00 and @T10:01:30
define "DifferenceCompared": difference in days between @2014-01-01 and @2014-01-10 > 5
define "DurationArithmetic": (days between @2014-01-01 and @2014-01-10) * 2
define "DurationNull": days between null and @2014-01-01
