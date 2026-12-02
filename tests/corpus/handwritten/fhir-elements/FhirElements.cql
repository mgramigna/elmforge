library FhirElements

using FHIR version '4.0.1'

parameter Periods List<FHIR.Period>

// Choice-typed elements, and elements of them, which each alternative may have.
define function Value(observation FHIR.Observation): observation.value

define function OneAlternative(observation FHIR.Observation): observation.value.start

define function ManyAlternatives(observation FHIR.Observation): observation.value.value

define function ListInChoice(observation FHIR.Observation): observation.value.coding

define function InheritedInChoice(observation FHIR.Observation): observation.value.id

define function ChoiceInBackbone(dosage FHIR.Dosage): dosage.doseAndRate.dose

define function NestedChoices(request FHIR.MedicationRequest): request.medication.reference

define function Extensions(patient FHIR.Patient): patient.extension.value

define function ChoiceOfClasses(activity FHIR.ActivityDefinition): activity.timing.repeat

define function ChoiceCast(observation FHIR.Observation): (observation.value as FHIR.Quantity).value

define function ChoiceCastStrictly(observation FHIR.Observation):
  (cast observation.value as FHIR.Period).start

define function ChoiceIs(observation FHIR.Observation): observation.value is FHIR.Quantity

define function ChoiceIsNull(observation FHIR.Observation): observation.value is null

define function ThroughAlias(observations List<FHIR.Observation>):
  observations O
    where O.value.unit is not null
    return O.value.unit

define function InLet(observations List<FHIR.Observation>):
  observations O
    let value: O.value
    return value.unit

define function FromTuple(observation FHIR.Observation):
  (Tuple { value: observation.value }).value.unit

define function Bound(interval Interval<DateTime>): interval.low

define function BoundClosed(intervals Interval<Integer>): intervals.highClosed

define function SortByElement(periods List<FHIR.Period>):
  periods P
    return P.start
    sort by value

define function SortByNestedElement(periods List<FHIR.Period>):
  periods P
    sort by start.value

define Starts: Periods.start.value
