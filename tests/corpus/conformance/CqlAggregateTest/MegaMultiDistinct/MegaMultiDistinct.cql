library MegaMultiDistinct

define "AggregateTests.MegaMultiDistinct":
  from ({1, 2, 2, 1}) X, ({1, 2, 1, 2}) Y, ({2, 1, 2, 1}) Z
  				  aggregate distinct Agg starting 1: Agg + X + Y + Z
