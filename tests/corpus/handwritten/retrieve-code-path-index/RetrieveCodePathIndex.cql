library RetrieveCodePathIndex

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

valueset "VS": 'urn:vs'

context Patient

define Indexed: [Encounter: type[0] in "VS"]
define Dotted: [Encounter: type[0].coding[1] in "VS"]
