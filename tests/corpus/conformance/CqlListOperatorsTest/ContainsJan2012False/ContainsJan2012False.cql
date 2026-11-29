library ContainsJan2012False

define "Contains.ContainsJan2012False":
  { DateTime(2012, 10, 5), DateTime(2012, 9, 5), DateTime(2012, 10, 1) } contains DateTime(2012, 1, 1)
