library ConditionalChoice

parameter IdChoice Choice<Integer, DateTime>

// No alternative is lost, whichever branch comes first.
define First: if true then IdChoice else 1

define Second: if true then 1 else IdChoice

define Case: case when true then 1 else IdChoice end
