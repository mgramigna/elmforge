library FunctionReturnMismatch

define function Whole() returns Integer: 1.5
define function Widen() returns Decimal: 1

define X: Whole() + 1
