library ChoiceCastRelated

using FHIR version '4.0.1'

define function Age(observation FHIR.Observation): observation.value as FHIR.Age
