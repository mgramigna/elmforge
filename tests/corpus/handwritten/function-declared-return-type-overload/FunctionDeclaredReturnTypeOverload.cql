library FunctionDeclaredReturnTypeOverload

using FHIR version '4.0.1'

define function Wider(patient FHIR.Patient) returns FHIR.Resource: patient

define function Overloaded(resource FHIR.Resource): 1

define function Overloaded(patient FHIR.Patient): 'patient'

define function Calls(patient FHIR.Patient): Overloaded(Wider(patient))
