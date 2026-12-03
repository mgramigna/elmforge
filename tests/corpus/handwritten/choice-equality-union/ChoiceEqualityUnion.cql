library ChoiceEqualityUnion

parameter IsChoice Choice<Integer, String>
parameter IdChoice Choice<Integer, DateTime>

// A String equals no DateTime, but the translator compares only the Integers.
define Different: IsChoice = IdChoice
