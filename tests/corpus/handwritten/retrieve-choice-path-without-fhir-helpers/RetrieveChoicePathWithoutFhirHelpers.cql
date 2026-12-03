library RetrieveChoicePathWithoutFhirHelpers version '1.0.0'

using FHIR version '4.0.1'

codesystem "RxNorm": 'http://www.nlm.nih.gov/research/umls/rxnorm'
valueset "Drugs": 'http://example.org/ValueSet/drugs'
code "Aspirin": '1191' from "RxNorm"
code "Ibuprofen": '5640' from "RxNorm"
concept "Painkillers": { "Aspirin", "Ibuprofen" }

parameter "Drug" Code

context Patient

// Each Medication type, by a value set.
define "Requests": [MedicationRequest: "Drugs"]
define "Administrations": [MedicationAdministration: "Drugs"]
define "Dispenses": [MedicationDispense: "Drugs"]
define "Statements": [MedicationStatement: "Drugs"]

// Each kind of terminology.
define "By Code System": [MedicationRequest: "RxNorm"]
define "By Code": [MedicationRequest: "Aspirin"]
define "By Concept": [MedicationRequest: "Painkillers"]
define "By Parameter": [MedicationRequest: "Drug"]
define "By FHIR Concept": [MedicationRequest: First([MedicationDispense]).medication as FHIR.CodeableConcept]
define "By FHIR Coding": [MedicationRequest: First([Encounter]).class]
define "By String": [MedicationRequest: 'aspirin']

// A comparator chooses a representation.
define "Path In": [MedicationRequest: medication in "Drugs"]
define "Path Equivalent": [MedicationRequest: medication ~ "Aspirin"]
define "Path Equal": [MedicationRequest: medication = "Aspirin"]

// Other types, with two alternatives or three.
define "Device Requests": [DeviceRequest: "Drugs"]
define "Device Requests By Code": [DeviceRequest: "Aspirin"]
define "Messages": [MessageDefinition: "Drugs"]
define "Guidance": [GuidanceResponse: "Drugs"]
define "Guidance By Code": [GuidanceResponse: "Aspirin"]

// In expressions, and nested.
define "Qualified": [FHIR.MedicationRequest: "Drugs"]
define "Queried": [MedicationRequest: "Drugs"] R where R.status is not null return R.medication
define "Exists": exists [MedicationRequest: "Drugs"]
define "With": [Encounter] E with [MedicationRequest: "Drugs"] R such that R.status is not null
define "Own Aliases": [MedicationRequest: "Drugs"] M
  with [MedicationDispense: "Drugs"] MR such that MR.status is not null and M.status is not null
define "Union": [MedicationRequest: "Drugs"] union [MedicationRequest: "Aspirin"]
define "In A Filter": [MedicationRequest: First([MedicationDispense: "Drugs"]).medication as FHIR.CodeableConcept]
define "In Terminology": [MedicationRequest: First([Encounter] MR return First(MR.type))]

define function "Function Of"(Drug System.Code): [MedicationRequest: Drug]
