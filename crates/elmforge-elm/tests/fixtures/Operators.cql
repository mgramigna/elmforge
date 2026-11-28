library Operators version '1.0.0'

parameter "Threshold" Integer default 10

define "Logic": (true and false) or not (true xor false) implies true
define "Nulls": null is null and Coalesce(null, 1, 2) = 1
define "Conditional": if 1 < 2 then 'yes' else 'no'
define "Case": case when 1 = 1 then 'one' when 2 = 2 then 'two' else 'other' end
define "SelectedCase": case 3 when 1 then 'a' when 3 then 'c' else 'z' end
define "Arithmetic": (1 + 2) * 3 - 4 div 2 mod 3 + 2 ^ 3
define "Mixed": 1 + 2.5
define "Comparison": 1 <= 2.0 and "Threshold" > 5
define "Between": 5 between 1 and 10
define "Conversion": ToString(5) & ToString(ToDecimal('1.5'))
define "Membership": 2 in { 1, 2, 3 } and Interval[1, 5] includes 3
define "Round": Round(3.14159, 2)
define "Substring": Substring('hello', 1, 3)
define "Cast": cast 1 as Integer
define "Is": 1 is Integer
define "Max": Max({ 1, 2, 3 })
define "Precision": @2024-01-01 same month as @2024-01-31
define "Difference": difference in days between @2024-01-01 and @2024-03-01
define "Now": Today() + 1 day
