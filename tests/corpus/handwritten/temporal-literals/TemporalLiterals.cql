library TemporalLiterals version '1.0.0'

define "Year": @2014
define "YearMonth": @2014-02
define "Date": @2014-02-03
define "LeapDay": @2024-02-29
define "LeapCentury": @2000-02-29
define "YearZero": @0000-01-01
define "MaxDate": @9999-12-31
define "YearDateTime": @2014T
define "YearUtc": @2014TZ
define "MonthDateTime": @2014-02T
define "DayDateTime": @2014-02-03T
define "Hour": @2014-02-03T04
define "Minute": @2014-02-03T04:05
define "Second": @2014-02-03T04:05:06
define "Millisecond": @2014-02-03T04:05:06.789
define "OneFractionDigit": @2014-02-03T04:05:06.7
define "TruncatedFraction": @2014-02-03T04:05:06.78951
define "Utc": @2014-02-03T04:05:06.789Z
define "HalfHourOffset": @2014-02-03T04:05+05:30
define "ThirdHourOffset": @2014-02-03T04:05+05:20
define "NegativeOffset": @2014-02-03T04:05:06-07:00
define "NegativeZeroOffset": @2014-02-03T04:05:06-00:00
define "MaxOffset": @2014-02-03T04:05:06+14:00
define "MinOffset": @2014-02-03T04:05:06-13:00
define "MaxDateTime": @9999-12-31T23:59:59.999
define "TimeHour": @T04
define "TimeMinute": @T04:05
define "TimeSecond": @T04:05:06
define "TimeFraction": @T23:59:59.5
define "TimeTruncated": @T23:59:59.99999
define "Compared": @2014-02-03 < @2014-02-04
define "Converted": ToDateTime(@2014-02-03)
