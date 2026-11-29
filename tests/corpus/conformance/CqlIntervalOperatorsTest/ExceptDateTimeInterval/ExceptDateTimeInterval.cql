library ExceptDateTimeInterval

define "Except.ExceptDateTimeInterval":
  Interval[DateTime(2012, 1, 5), DateTime(2012, 1, 15)] except Interval[DateTime(2012, 1, 7), DateTime(2012, 1, 15)]
