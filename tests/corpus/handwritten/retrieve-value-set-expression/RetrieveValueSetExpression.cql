library RetrieveValueSetExpression

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter Values System.ValueSet
parameter Systems System.CodeSystem

context Patient

define Primary: [Condition: Values]
define PathOfList: [Condition: category in Values]
define InCodeSystem: [Condition: Systems]
