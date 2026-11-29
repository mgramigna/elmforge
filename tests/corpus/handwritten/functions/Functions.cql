library Functions version '1'

define function Double(x Integer): x * 2
define function Double(x Decimal): x * 2.0
define function "Add Up"(a Integer, b Integer) returns Integer: a + b
define private function Seven(): 7
define fluent function triple(x Integer): x * 3
define fluent function scaled(x Decimal, by Decimal) returns Decimal: x * by
define function IsSpecial(s String) returns Boolean: external
define function Abs(i Integer): i
define function Halve(d Decimal): d / 2
define function Ones(xs List<Integer>): xs
define function Later(): Earlier() + 1
define function Earlier(): Seven()
define function Shadowed(Value Integer): Value

define Value: 0
define A: Double(1)
define B: Double(1.5)
define C: "Add Up"(1, 2)
define D: 4.triple()
define E: 2.5.scaled(2).scaled(1.5)
define F: IsSpecial('x')
define G: Abs(-1)
define H: Halve(3)
define I: Ones({1, 2})
define J: Later()
define K: Halve(null)
define L: (Seven() + 1).triple()
define M: Shadowed(Value)
