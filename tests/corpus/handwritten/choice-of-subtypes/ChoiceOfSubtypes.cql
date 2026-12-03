library ChoiceOfSubtypes

using FHIR version '4.0.1'

define function F(resource FHIR.DomainResource): 'domain'

// Every alternative is a DomainResource.
define function Every(choice Choice<FHIR.Patient, FHIR.Observation>): F(choice)

// Only some are.
define function Some(choice Choice<FHIR.Patient, String>): F(choice)
