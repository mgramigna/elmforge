library TimeNotEqualTrue

define "NotEqual.TimeNotEqualTrue":
  Interval[@T10:00:00.000, @T19:59:59.999] != Interval[@T10:10:00.000, @T19:59:59.999]
