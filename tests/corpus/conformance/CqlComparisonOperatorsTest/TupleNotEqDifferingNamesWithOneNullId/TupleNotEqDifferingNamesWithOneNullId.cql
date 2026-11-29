library TupleNotEqDifferingNamesWithOneNullId

define "Not Equal.TupleNotEqDifferingNamesWithOneNullId":
  Tuple{ Id : null, Name : 'John' } != Tuple{ Id : 1, Name : 'Joe' }
