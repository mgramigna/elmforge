library RetrieveRelatedContext version '1.0.0'

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'
include RetrieveRelatedContextLib version '1.0.0' called Lib

valueset "Drugs": 'http://example.org/ValueSet/drugs'
valueset "Exams": 'http://example.org/ValueSet/exams'
valueset "Mother Relationship": 'http://example.org/ValueSet/mother'

parameter "Id" String

context Patient

define "Mother": singleton from ([RelatedPerson: "Mother Relationship"])

define "Bare": ["Mother" -> Observation]
define "Filtered": ["Mother" -> Observation: "Exams"]
define "Path": ["Mother" -> Observation: category in "Exams"]
define "Qualified Type": ["Mother" -> FHIR.Observation: "Exams"]
define "Subject": [Patient -> Observation]
define "Choice Path": ["Mother" -> MedicationRequest: "Drugs"]
define "Device Requests": ["Mother" -> DeviceRequest: "Drugs"]
define "Sorted": Last(["Mother" -> Observation: "Exams"] Exam sort by issued.value)

define "Alias": [RelatedPerson] P return [P -> Observation: "Exams"]
define "Let": [RelatedPerson] P let Q: P return [Q -> Observation]
define "Capture": [RelatedPerson] MR return [MR -> MedicationRequest: "Drugs"]
define "Included": [Lib.Mother -> Observation]
define "Element": ["Mother".id.value -> Observation]
define "Tuple Element": ["Pair".mother -> Observation]
define "Pair": Tuple { mother: "Mother" }
define "Nested": ["Mother" -> Observation: code ~ First(["Mother" -> Condition]).code]

define "Primitive": ["Id" -> Observation]

define "Nothing": null
define "Null": ["Nothing" -> Observation]

define "Choice": if true then "Mother" else 'id'
define "Choice Context": ["Choice" -> Observation]

define function "Operand"(person FHIR.RelatedPerson): [person -> Observation]

context Unfiltered

define "Unfiltered Parameter": ["Id" -> Observation]
