library ChoiceOverloadAmbiguous

using FHIR version '4.0.1'

define function F(x FHIR.Quantity): 1

define function F(x FHIR.CodeableConcept): 2

// An Age is a Quantity, so either overload may be meant.
define function G(x Choice<FHIR.Age, FHIR.CodeableConcept>): F(x)
