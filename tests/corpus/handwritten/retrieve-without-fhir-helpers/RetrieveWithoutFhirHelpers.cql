library RetrieveWithoutFhirHelpers

using FHIR version '4.0.1'

codesystem "CS": 'urn:cs'
valueset "VS": 'urn:vs'
code "C": 'c' from "CS"
concept "Co": {"C"} display 'co'

context Patient

define ByValueSet: [Condition: "VS"]
define ByCode: [Condition: "C"]
define ByConcept: [Condition: "Co"]
define PathOfCoding: [Encounter: class ~ "C"]
define PathOfModelType: [Condition: Patient.maritalStatus]
