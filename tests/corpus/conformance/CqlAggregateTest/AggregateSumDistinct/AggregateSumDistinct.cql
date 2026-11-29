library AggregateSumDistinct

define "AggregateTests.AggregateSumDistinct":
  ({ 1, 1, 2, 2, 2, 3, 4, 4, 5 }) Num
  				  aggregate distinct Result: Coalesce(Result, 0) + Num
