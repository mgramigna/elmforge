library LogicalPrecedence version '1'

define A: true and false and true
define B: not true and false
define C: true or false and true implies false xor true
define D: not not (null)
define E: true implies null
