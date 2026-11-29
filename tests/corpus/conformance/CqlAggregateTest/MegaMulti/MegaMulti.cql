library MegaMulti

define "AggregateTests.MegaMulti":
  from ({1, 2}) X, ({1, 2}) Y, ({1, 2}) Z
  				  aggregate Agg starting 0: Agg + X + Y + Z
