library T version '1'
define function "Abs"(x Decimal): x
define function h(x Long): 'long'
define function h(x Decimal): 'dec'
define function k(a Integer, b Decimal): 'id'
define function k(a Decimal, b Integer): 'di'
define S1: Abs(1)
define S2: h(1)
define S3: k(1, 1)
define S4: Interval[1, 5] includes 3
define S5: Interval[1, 5] includes Interval[2, 3]
define S6: Interval[1, null] properly includes null
