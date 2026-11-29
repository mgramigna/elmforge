library TupleNotEqMatchingNamesWithNullIDs

define "Not Equal.TupleNotEqMatchingNamesWithNullIDs":
  Tuple{ Id : null, Name : 'John' } != Tuple{ Id : null, Name : 'John' }
