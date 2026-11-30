library Quantity version '1.0.0'

define "Mass": 5.0 'mg'
define "LeadingZeros": 007.50 'mg'
define "IntegerLooking": 2147483648 'mg'
define "Negated": -1 'cm'
define "Annotated": 3 '{tablets}'
define "Compound": 1 'g/(kg.d)'
define "Special": 37 'Cel'
define "Arbitrary": 10 '[IU]'
define "BareKeyword": 3 days
define "QuotedKeyword": 3 'weeks'
define "QuotedSingular": 1 'year'
define "UcumDay": 1 'd'
define "RatioWithUnits": 1 'mg':2 'mL'
define "RatioWithoutUnits": 1:128
define "RatioMixed": 5 'mg':10
define "RatioZeroDenominator": 1 'mg':0 'mL'
define "RatioCalendar": 1 day:2 'h'
define "Sum": 1 'g' + 2.5 'g'
define "TimesInteger": 2 'cm' * 3
define "Compare": 1 'm' > 10 'cm'
define "Equivalent": 1 'cm' ~ 0.01 'm'
define "RatioEqual": 1:2 = 2:4
define "ConvertKeyword": convert 3 days to hours
define "ConvertQuotedKeyword": convert 3 'days' to 'weeks'
define "ConvertUcum": convert 5 'mg' to 'g'
define "Extents": maximum Quantity > minimum Quantity
define "QuantityInIf": if true then 1 'g' else 2
define "QuantityToString": ToString(5 'mg')
define "StringUnitNotChecked": ToQuantity('5 \'foo\'')
