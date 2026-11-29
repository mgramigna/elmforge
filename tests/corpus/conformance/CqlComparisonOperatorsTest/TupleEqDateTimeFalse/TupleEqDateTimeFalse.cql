library TupleEqDateTimeFalse

define "Equal.TupleEqDateTimeFalse":
  Tuple { dateId: 1, Date: DateTime(2012, 10, 5, 0, 0, 0, 0) } = Tuple { dateId: 1, Date: DateTime(2012, 10, 5, 5, 0, 0, 0) }
