library ChoiceElementUnknown

using FHIR version '4.0.1'

define function F(observation FHIR.Observation): observation.value.nope
