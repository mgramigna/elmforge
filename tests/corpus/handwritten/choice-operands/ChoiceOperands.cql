library ChoiceOperands

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter O FHIR.Observation

parameter IsChoice Choice<Integer, String>
parameter IdChoice Choice<Integer, DateTime>

parameter Any3 Choice<Integer, String, DateTime>

parameter Choices List<Choice<Integer, String>>

define function FI(x Integer): x

define function FIS(x Choice<Integer, String>): x

define function FISD(x Choice<Integer, String, DateTime>): x

// A choice is cast to the alternative an operator takes.
define Cast: IsChoice + 3

define CastEqual: IsChoice = 3

define CastConcatenate: IsChoice & 'x'

define CastArgument: FI(IsChoice)

define CastIn: IsChoice in { 1 }

define Convert: convert IsChoice to String

// Between choices: a subset, a superset, and an overlap.
define Subset: FISD(IdChoice)

define Superset: FIS(Any3)

define Overlap: FIS(IdChoice)

define Member: FIS(3)

define Converted: FIS(O.status)

define ConvertedChoice: FIS(O.value)

// Narrowed by conversion: of one alternative, and of several.
define OneAlternative: O.value > 5 'mg'

define TwoAlternatives: O.effective during Interval[@2020-01-01T00:00:00, @2021-01-01T00:00:00]

define ThroughInterval: O.effective starts before @2020-01-01T00:00:00

define Promoted: O.effective same or before @2020-01-01T00:00:00

define Between: O.effective between @2020-01-01T00:00:00 and @2021-01-01T00:00:00

define Alternative: O.value ~ O.code

define Nullable: O.value is null

define Elements: O.component C return C.value < 5 'mg'

define Distinct: distinct Choices

define First: First(Choices)

define IsEqual: Choices = Choices

define Comparand: case IsChoice when 3 then 1 else 2 end

define Compared: case when IsChoice is Integer then IsChoice else null end
