library FhirpathQualifiedType

using FHIR version '4.0.1'

define function As(observation FHIR.Observation): observation.value.as(FHIR.Quantity)

define function Is(observation FHIR.Observation): observation.value.is(FHIR.Quantity)

define function OfType(observation FHIR.Observation): observation.value.ofType(FHIR.Quantity)
