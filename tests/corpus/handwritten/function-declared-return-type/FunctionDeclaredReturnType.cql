library FunctionDeclaredReturnType

using FHIR version '4.0.1'

define function Wider(patient FHIR.Patient) returns FHIR.Resource: patient
