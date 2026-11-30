library TemporalComponents version '1.0.0'

define "Year": year from @2014-02-03T04:05:06.789+01:00
define "Month": month from @2014-02-03
define "Day": day from DateTime(2014, 2, 3)
define "Hour": hour from @T04:05
define "Minute": minute from @T04:05
define "Second": second from @2014-02-03T04:05:06
define "Millisecond": millisecond from @T04:05:06.789
define "HourOfDate": hour from @2014-02-03
define "DateOfDateTime": date from @2014-02-03T04:05
define "DateOfDate": date from @2014-02-03
define "TimeOfDateTime": time from @2014-02-03T04:05
define "Offset": timezoneoffset from @2014-02-03T04:05-05:30
define "OffsetOfDate": timezoneoffset from @2014-02-03
define "Arithmetic": year from @2014 + 1
define "Nested": month from (date from Now())
define "Now": Now()
define "Today": Today()
define "TimeOfDay": TimeOfDay()
define "DateNamedLikeAKeyword": Today() = Today()
