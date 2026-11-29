library Helpers version '1.0'

include Common version '2'

codesystem "LOINC": 'http://loinc.org'
code "Glucose": '2345-7' from "LOINC"
parameter Limit Integer default 3
define Ten: Common.Base
define private Hidden: 2
define function Twice(i Integer): i * 2
define function Twice(d Decimal): d * 2.0
define fluent function triple(i Integer): i * 3
