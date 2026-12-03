library ChoiceTypeParameter

parameter IsChoice Choice<Integer, String>
parameter Choices List<Choice<Integer, String>>

define In: IsChoice in Choices

define Message: Message(IsChoice, true, 'code', 'Message', 'text')
