library Long version '1.0.0'

// The most negative Long is a negated literal, as for Integer.
define "MinLong": -9223372036854775808L
define "LeadingZeros": 007L
// Integer converts implicitly to Long, and Long to Decimal.
define "LongPlusInteger": 1 + 2L
define "LongTimesDecimal": 2L * 1.5
define "LongDivide": 7L / 2L
define "LongComparedWithInteger": 3L > 2
define "LongBetween": 2 between 1L and 3L
define "LongBranches": if true then 1 else 2L
define "LongList": { 1, 2L }
define "LongCase": case when false then 1L else null end
define "LongExtents": maximum Long - minimum Long
define "LongNull": Abs(null as Long)
define "LongRound": Round(5L)
define "LongCoalesce": Coalesce(null, 1L)
// A Decimal beyond the required range compiles, with a warning.
define "PreciseDecimal": 0.123456789
