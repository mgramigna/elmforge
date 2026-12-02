library ListTraversalNestedLists

using FHIR version '4.0.1'

define function Nested(patients List<List<FHIR.Patient>>): patients.id

define function Flattened(patients List<List<FHIR.Patient>>): patients.name

define function Deeper(patients List<List<List<FHIR.Patient>>>): patients.name.given

define function FromAlias(patients List<List<FHIR.Patient>>):
  patients P
    return P.id
