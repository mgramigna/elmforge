library FunctionRecursion

define function Countdown(n Integer) returns Integer:
  if n <= 0 then 0 else Countdown(n - 1)
define function Ping(n Integer): Pong(n)
define function Pong(n Integer): Ping(n)

define X: Countdown(3)
