library ListSelectors version '1.0.0'

// Mixed-type elements take their common type, whatever their order.
define "Integer Then Decimal": { 1, 2.0 }
define "Decimal Then Integer": { 2.0, 1 }
define "Integer Then Long": { 1, 2L }
define "Long Then Integer": { 2L, 1 }
define "Quantity Then Integer": { 2 'mg', 1 }
define "Integer Then Quantity": { 1, 2 'mg' }
define "Null Then Integer": { null, 1 }
define "Integer Then Null": { 1, null }
define "Integer List Then Decimal List": { { 1 }, { 2.0 } }
define "Decimal List Then Integer List": { { 2.0 }, { 1 } }

// A declared element type converts every element to it.
define "Declared Decimal": List<Decimal> { 1, 2.0 }
define "Declared Empty": List<Integer> { }
define "Declared Null": List<Integer> { null }
define "Declared Any": List<Any> { 1, 'a' }
define "Undeclared Keyword": List { 1, 2 }
