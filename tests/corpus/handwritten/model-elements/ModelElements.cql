library ModelElements

using FHIR version '4.0.1'

define function Own(patient FHIR.Patient): patient.birthDate

define function Inherited(patient FHIR.Patient): patient.id

define function Listed(patient FHIR.Patient): patient.name

define function Through(patients List<FHIR.Patient>): patients P return P.gender
