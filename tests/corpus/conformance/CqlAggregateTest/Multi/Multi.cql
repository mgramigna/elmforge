library Multi

define "AggregateTests.Multi":
  from ({1}) X, ({2}) Y, ({3}) Z
  				  aggregate Agg: Coalesce(Agg, 0) + X + Y + Z
