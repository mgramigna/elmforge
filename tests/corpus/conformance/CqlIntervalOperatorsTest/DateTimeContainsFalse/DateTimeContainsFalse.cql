library DateTimeContainsFalse

define "Contains.DateTimeContainsFalse":
  Interval[DateTime(2012, 1, 1), DateTime(2012, 1, 15)] contains DateTime(2012, 1, 16)
