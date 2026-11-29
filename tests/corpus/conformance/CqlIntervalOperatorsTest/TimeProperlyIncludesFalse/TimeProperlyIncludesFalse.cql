library TimeProperlyIncludesFalse

define "ProperlyIncludes.TimeProperlyIncludesFalse":
  Interval[@T12:00:00.000, @T21:59:59.999] properly includes Interval[@T12:01:01.000, @T22:00:00.000]
