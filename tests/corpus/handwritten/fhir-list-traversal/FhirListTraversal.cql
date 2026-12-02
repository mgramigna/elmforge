library FhirListTraversal

using FHIR version '4.0.1'

define function Single(patient FHIR.Patient): patient.name.family

define function Listed(patient FHIR.Patient): patient.name.given

define function Twice(patients List<FHIR.Patient>): patients.name.given

define function Choices(observations List<FHIR.Observation>): observations.value

define function ListsInChoices(observations List<FHIR.Observation>): observations.value.coding

define function SeveralInChoices(observations List<FHIR.Observation>): observations.value.value

define function Deep(observation FHIR.Observation): observation.component.code.coding.code.value

define function OfQuery(patients List<FHIR.Patient>):
  (patients P where P.name is not null).name.family

define function FromAlias(patients List<FHIR.Patient>):
  patients P
    return P.name.given

define function FromLet(patients List<FHIR.Patient>):
  patients P
    let names: P.name
    return names.family

define function OfTuples(patient FHIR.Patient):
  ({ Tuple { name: patient.name } }).name.family

define function OfIntervals(intervals List<Interval<Integer>>): intervals.low

define function OfCodes(codes List<System.Code>): codes.display
