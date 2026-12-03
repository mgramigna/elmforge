library CaseComparandConversion

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter Subject FHIR.Observation

define Number: case 1 when 2.0 then 'two' else 'other' end

define Status: case Subject.status when 'final' then 1 else 2 end
