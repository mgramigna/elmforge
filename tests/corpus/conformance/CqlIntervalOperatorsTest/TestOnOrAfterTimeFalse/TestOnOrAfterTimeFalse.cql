library TestOnOrAfterTimeFalse

define "OnOrAfter.TestOnOrAfterTimeFalse":
  Interval[@T10:00:00.000, @T19:59:59.999] on or after hour of Interval[@T08:00:00.000, @T11:59:59.999]
