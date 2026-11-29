library ExceptTimeInterval

define "Except.ExceptTimeInterval":
  Interval[@T05:59:59.999, @T10:59:59.999] except Interval[@T08:59:59.999, @T10:59:59.999]
