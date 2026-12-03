library RetrieveRelatedContextList version '1.0.0'

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

valueset "Drugs": 'http://example.org/ValueSet/drugs'
valueset "Exams": 'http://example.org/ValueSet/exams'
valueset "Mother Relationship": 'http://example.org/ValueSet/mother'

context Patient

define "Mother": singleton from ([RelatedPerson: "Mother Relationship"])

define "Mothers": [RelatedPerson: "Mother Relationship"]
define D: ["Mothers" -> Observation]
