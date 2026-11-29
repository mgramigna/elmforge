library FluentFunctionCalledNormally

define fluent function triple(x Integer): x * 3

define Dotted: 4.triple()
define Plain: triple(4)
