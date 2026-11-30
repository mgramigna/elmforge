library Types version '1.0.0'

define "IsList": { 1 } is List<Integer>
define "IsUnrelated": 'a' is Integer
define "IsNull": null is Decimal
define "AsList": null as List<String>
define "AsSupertype": 1 as Any
define "CastNull": cast null as Integer
define "CastAndCompare": cast null as Integer = 1
define "CastIsTest": cast 1 is Integer as Boolean
define "ConvertSameType": convert 5 to Integer
define "ConvertNull": convert null to String
define "ConvertImplicit": convert 5 to Long
define "ConvertExplicit": convert 2.5 to String
define "ConvertQualified": convert '1' to System.Decimal
define "ConvertThenAdd": convert '1' to Integer + 1
define "ConvertNested": convert convert 1 to String to Integer
define "ToStringOfLong": ToString(5L)
define "ToChars": ToChars('ab')
define "ConvertsToInteger": ConvertsToInteger('1')
define "ConvertsToNull": ConvertsToDate(null)
define "ToBooleanFromLong": ToBoolean(0L)
define "ImplicitToQuantity": ToString(1 as Integer) + ToString(ToQuantity(1))
