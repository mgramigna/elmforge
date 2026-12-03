library RetrieveListOfCodes

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

codesystem "CS": 'urn:cs'
code "C": 'c' from "CS"

parameter Codes List<Code>

context Patient

define Primary: [Condition: {"C"}]
define Parameter: [Condition: Codes]
define Equal: [Condition: code = {"C"}]
define Equivalent: [Condition: code ~ {"C"}]
define PathOfList: [Condition: category in {"C"}]
