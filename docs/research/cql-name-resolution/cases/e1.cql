library E1
include Lib called L
define QX: L.X
define QP: L.P
define QF: L.Twice(2)
define FluentLib: 2.triple()
define function Abs(i Integer): i
define LocalShadowsSystem: Abs(-1)
define fluent function dbl(i Integer): i * 2
define FluentLocal: 3.dbl()
define F: 1
define function F(): 2
define CallF: F()
define RefF: F
