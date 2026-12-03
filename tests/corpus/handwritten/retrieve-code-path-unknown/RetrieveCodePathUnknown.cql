library RetrieveCodePathUnknown

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

valueset "VS": 'urn:vs'

context Patient

define A: [Condition: nope in "VS"]
