library Retrieves

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'
include RetrievesLib called Lib

codesystem "CS": 'urn:cs'
valueset "VS": 'urn:vs'
code "C": 'c' from "CS"
concept "Co": {"C"} display 'co'

parameter V System.Vocabulary

define Unfiltered: [Encounter]

context Patient

define Bare: [Encounter]
define Qualified: [FHIR.Encounter]
define Quoted: ["Encounter"]
define Parenthesized: ([Encounter: "VS"])

define ByValueSet: [Condition: "VS"]
define ByCodeSystem: [Condition: "CS"]
define ByCode: [Condition: "C"]
define ByConcept: [Condition: "Co"]
define ByIncludedValueSet: [Condition: Lib."VS"]
define ByIncludedCode: [Condition: Lib."C"]
define ByExpression: [Condition: if true then "C" else null]
define BySelector: [Condition: Concept { codes: { "C" } }]
define ByNull: [Condition: null]

define PathIn: [Condition: severity in "VS"]
define PathInCodeSystem: [Condition: code in "CS"]
define PathInParenthesized: [Condition: code in ("VS")]
define PathEqual: [Condition: code = "C"]
define PathEqualConcept: [Condition: code = "Co"]
define PathEquivalent: [Condition: code ~ "C"]
define PathEquivalentConcept: [Condition: code ~ "Co"]
define PathOfList: [Condition: category in "VS"]
define PathOfCoding: [Encounter: class in "VS"]
define PathOfCodingCode: [Encounter: class ~ "C"]
define PathOfCodingEqual: [Encounter: class = "C"]
define PathOfString: [Encounter: status in "VS"]
define PathOfStringValue: [Encounter: status ~ 'finished']
define PathKeyword: [Encounter: "class" in "VS"]
define PathOfModelType: [Condition: Patient.maritalStatus]
define PathOfModelCoding: [Encounter: class ~ First(Patient.maritalStatus.coding)]

define Dotted: [Encounter: hospitalization.dischargeDisposition in "VS"]
define DottedString: [Encounter: class.system = 'urn:cs']
define ThroughList: [Encounter: diagnosis.use in "VS"]
define PrimaryThroughList: [OperationOutcome: "VS"]
define ChoiceIn: [Observation: value in "VS"]
define ChoiceEquivalent: [Observation: value ~ "C"]
define ChoiceConcept: [Observation: value ~ "Co"]

define ListOfCodings: [Encounter: class in Patient.maritalStatus.coding]
define ListOfConcepts: [Condition: { Patient.maritalStatus }]
define ListOfStrings: [Encounter: status in { 'finished' }]

define MismatchIn: [Condition: code in "C"]
define MismatchEqualValueSet: [Condition: code = "VS"]
define MismatchEquivalentValueSet: [Condition: code ~ "VS"]
define MismatchEquivalentCode: [Condition: category ~ "C"]
define MismatchConcept: [Encounter: class ~ "Co"]
define MismatchString: [Condition: 'c']
define MismatchReference: [Provenance: target in "VS"]
define MismatchVocabulary: [Condition: V]
define MismatchPeriod: [Encounter: period in "VS"]

define Source: [Encounter: "VS"] E where E.status is not null return E.id
define Sources: from [Encounter] E, [Condition: "VS"] D where E.id = D.id return E.id
define Related: [Encounter] E with [Condition: "VS"] D such that E.id = D.id
define Exists: exists [Encounter]
define Singleton: singleton from ([Encounter])
define Union: [Encounter] union [Encounter: "VS"]
define UnionOfTypes: [Encounter] union [Condition]
define Elements: ([Encounter]).status
define function InFunction(encounter FHIR.Encounter):
  [Condition: "VS"] D where D.encounter.reference = encounter.id
