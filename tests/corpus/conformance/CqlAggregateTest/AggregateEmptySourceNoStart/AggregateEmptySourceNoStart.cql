library AggregateEmptySourceNoStart

define "AggregateTests.AggregateEmptySourceNoStart":
  ({ } as List<Integer>) Num aggregate Result: Coalesce(Result, 0) + Num
