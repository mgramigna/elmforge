library Arithmetic version '1'

define Precedence: 1 + 2 * 3 ^ 2 - 10 div 3 mod 2 / 4
define Prefixes: -2 ^ 2 + +3 - -(4)
define MinInteger: -2147483648
define MixedChain: 1 + 2.5 * 3 - 4
define MixedComparison: 1 < 1.5 and 2.0 >= 2 and 3 != 3.0 and 4 !~ 4.5
define ProperlyBetween: 2 properly between 1 and 2.5
define BetweenReference: MixedChain between 0 and 10
define Successors: predecessor of 1.5 + successor of (2 * 3)
define Functions: Round(Abs(-2.567) + Floor(3), 2) + Truncate(Power(2, 0.5))
define Logarithms: Log(Exp(1), Ln(10)) + Precision(1.50)
define Extents: maximum Integer - minimum Integer
define DecimalExtent: maximum Decimal > minimum Decimal
define Branches: if 1 > 0 then 1 else 2.0
define Conversions: { 1, 2.0, -3 }
define Explicit: ToDecimal(1) + ToDecimal('2.5')
define Boundaries: LowBoundary(1.5, 2) + HighBoundary(1.5, 2)
