library ChoiceEquality

parameter IsChoice Choice<Integer, String>

// Equal alternatives do not decide between the overloads for each of them.
define Same: IsChoice = IsChoice

define Equivalent: IsChoice ~ IsChoice

define ToNull: IsChoice = null
