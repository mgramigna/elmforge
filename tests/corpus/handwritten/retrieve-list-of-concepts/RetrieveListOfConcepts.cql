library RetrieveListOfConcepts

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter Concepts List<Concept>

context Patient

define Primary: [Condition: Concepts]
define Path: [Condition: code in Concepts]
