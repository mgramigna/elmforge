library FhirMethods

using FHIR version '4.0.1'

define function Where(patient FHIR.Patient): patient.name.where(family is not null)

define function WhereThis(patient FHIR.Patient): patient.name.where($this.family is not null)

define function WhereTraversed(patient FHIR.Patient):
  patient.name.where(family.value = 'a').given.value

define function WhereSingular(patient FHIR.Patient): patient.where(active.value)

define function WhereNested(patient FHIR.Patient):
  patient.contact.where(telecom.where(value is null).exists())

define function Select(patient FHIR.Patient): patient.name.select(family)

define function SelectList(patient FHIR.Patient): patient.name.select(given)

define function SelectSingular(patient FHIR.Patient): patient.select(name)

define function SelectChoice(observation FHIR.Observation): observation.component.select(value)

define function Exists(patient FHIR.Patient): patient.name.exists()

define function ExistsWhere(patient FHIR.Patient): patient.name.exists(family is null)

define function All(patient FHIR.Patient): patient.name.all(family is null)

define function Repeat(questionnaire FHIR.Questionnaire): questionnaire.item.repeat(item)

define function As(observation FHIR.Observation): observation.value.as(Quantity)

define function AsString(observation FHIR.Observation): observation.value.as('FHIR.Quantity').unit

define function Is(observation FHIR.Observation): observation.value.is(Quantity)

define function OfType(observation FHIR.Observation): observation.component.value.ofType(Quantity)

define function OfTypeSingular(observation FHIR.Observation): observation.value.ofType(string)

define function First(patient FHIR.Patient): patient.name.first().given.first()

define function Last(patient FHIR.Patient): patient.name.last().family

define function Single(patient FHIR.Patient): patient.name.single().period

define function Slices(patient FHIR.Patient): patient.name.skip(1).take(2).tail()

define function Count(patient FHIR.Patient): patient.name.count()

define function Empty(patient FHIR.Patient): patient.name.empty()

define function HasValue(patient FHIR.Patient): patient.active.hasValue()

define function Distinct(patient FHIR.Patient): patient.name.distinct()

define function Combine(patient FHIR.Patient): patient.name.combine(patient.contact.name)

define function Union(patient FHIR.Patient): patient.name.union(patient.contact.name)

define function Trace(patient FHIR.Patient): patient.name.trace('names').family

define function Iif(patient FHIR.Patient):
  patient.active.value.iif(patient.name.first(), patient.contact.name.first())

define function IifList(patient FHIR.Patient):
  patient.name.family.value.select($this = 'a').iif(1, 2)

define fluent function family(name FHIR.HumanName): name.family

define fluent function prefixed(name FHIR.HumanName, prefix String): prefix & name.family.value

define function Fluent(patient FHIR.Patient): patient.name.select(family())

define function FluentArguments(patient FHIR.Patient): patient.name.select(prefixed('a'))

// The nested query's names come first, and `family` is no longer the item's.
define function NestedQuery(patient FHIR.Patient):
  patient.name.where(exists (patient.contact C where C.name.family.value = $this.family.value))

// Element names of the item come before aliases and operands.
define function Precedence(given FHIR.Patient):
  given.name family
    return all { family }.where(family.value = 'a')
