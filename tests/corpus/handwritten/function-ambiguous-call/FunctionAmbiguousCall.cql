library FunctionAmbiguousCall

define function Double(x Integer): x * 2
define function Double(x Decimal): x * 2.0

define X: Double(null)
