library TestOnOrAfterTimeTrue

define "OnOrAfter.TestOnOrAfterTimeTrue":
  Interval[@T10:00:00.000, @T19:59:59.999] on or after hour of Interval[@T08:00:00.000, @T09:59:59.999]
