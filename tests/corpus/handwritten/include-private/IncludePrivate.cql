library IncludePrivate

include Secrets called S

define A: S.Visible
define B: S.Hidden
define C: S.Helper(1)
define D: S.Missing
define E: S
