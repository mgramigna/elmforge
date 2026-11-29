library TestOnOrAfterNull

define "OnOrAfter.TestOnOrAfterNull":
  Interval[@2012-12-01, @2013-12-01] on or after (null as Interval<Date>)
