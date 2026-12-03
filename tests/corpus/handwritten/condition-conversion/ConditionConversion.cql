library ConditionConversion

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter Patients List<FHIR.Patient>

parameter Subject FHIR.Patient

define Active: Patients P where P.active return P

define Case: case when Subject.active then 1 else 2 end
