library Literals version '1.0.0'

define "Boolean": true
define "Null": null
define "Integer": 42
define "LeadingZeros": 007
define "Decimal": 3.14159
define "DecimalScale": 5.0
define "Negative": -12.50
define "String": 'it\'s "quoted" \u00e9 é\n\t/'
define "Quantity": 5.0 'mg'
define "QuantityScale": 0.50 'mg'
define "IntegerQuantity": 3 'days'
define "Date": @2024-02-29
define "DateTime": @2024-02-29T13:45:00.000Z
define "Time": @T08:30
define "Ratio": 1 'mg' : 2 'mL'
define "List": { 1, 2, 3 }
define "EmptyList": List<Integer>{}
define "Tuple": Tuple { a: 1, b: 'two' }
define "Interval": Interval[1, 10)
define "DecimalInterval": Interval(1.5, null]
