library TimeContainsFalse

define "Contains.TimeContainsFalse":
  Interval[@T01:59:59.999, @T10:59:59.999] contains @T15:59:59.999
