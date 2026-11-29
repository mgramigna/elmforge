library AggregateSumWithNull

define "AggregateTests.AggregateSumWithNull":
  ({ 1, 2, 3, 4, 5 }) Num
  				  aggregate Result: Coalesce(Result, 0) + Num
