library ChoiceCastUnrelated

using FHIR version '4.0.1'

define function Cast(observation FHIR.Observation): observation.value as FHIR.Patient
