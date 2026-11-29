library TestOnOrBeforeNull

define "OnOrBefore.TestOnOrBeforeNull":
  Interval[@2012-12-01, @2013-12-01] on or before (null as Interval<Date>)
