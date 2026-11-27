library A3
define function F(n Integer) returns Integer: if n <= 0 then 0 else F(n - 1)
define G: F(3)
