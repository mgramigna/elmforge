library TupleEqDifferentNamesWithOneNullId

define "Equal.TupleEqDifferentNamesWithOneNullId":
  Tuple { Id : null, Name : 'John' } = Tuple { Id : 1, Name : 'James' }
