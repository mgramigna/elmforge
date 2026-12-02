library UsingFhir version '1.0'

using FHIR version '4.0.1'

parameter Subject FHIR.Patient
parameter Unqualified Encounter
parameter Primitive FHIR.string
parameter Lower FHIR.dateTime
parameter Nested FHIR.Account.Coverage
parameter NestedInName "Account.Coverage"
parameter NestedQualified FHIR."Account.Coverage"
parameter Many List<FHIR.Observation>
parameter Deep List<List<Condition>>
parameter Range Interval<FHIR.Quantity>
// In FHIR and in System: the declared model's type.
parameter ModelQuantity Quantity
parameter SystemQuantity System.Quantity
// Only in System, whose type names differ by case from FHIR's.
parameter SystemCode Code
parameter SystemDateTime Interval<DateTime>

define function External(patient FHIR.Patient, names List<HumanName>) returns FHIR.Reference: external

define function Same(patient FHIR.Patient) returns FHIR.Patient: patient

define function Widest(patient FHIR.Patient): Takes(patient)

define function Takes(resource FHIR.Resource): resource is null

define function Overloaded(resource FHIR.Resource): 1

define function Overloaded(patient FHIR.Patient): 2

define function CallsOwn(patient FHIR.Patient): Overloaded(patient)

define function CallsInherited(account FHIR.Account): Overloaded(account)

define function Casts(resource FHIR.Resource): resource as FHIR.Patient

define function CastsStrictly(resource FHIR.Resource): cast resource as FHIR.Patient

define function Widens(patient FHIR.Patient): patient as FHIR.DomainResource

define function Tests(resource FHIR.Resource): resource is FHIR.Patient

define function Converts(value System.Any): convert value to FHIR.Patient

define NullPatient: null as FHIR.Patient

define NullPatients: null as List<FHIR.Patient>

define Empty: List<FHIR.Patient>{ }

define function Listed(patient FHIR.Patient): List<FHIR.Resource>{ patient, null }

define function Absorbed(resource FHIR.Resource, patient FHIR.Patient): { resource, patient }

define function Chosen(a FHIR.integer, b FHIR.positiveInt): if true then a else b

define function FirstOf(patients List<FHIR.Patient>): First(patients)

define function Any(patients List<FHIR.Patient>): exists patients

define function Queried(patients List<FHIR.Patient>): patients P where P is not null return Tuple { patient: P }
