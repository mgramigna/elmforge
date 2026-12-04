library ChoiceRepeatedAlternative

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter Requested List<Tuple { at Choice<FHIR.dateTime, FHIR.instant> }>

parameter Done List<Tuple { at FHIR.dateTime }>

// Both tuples have `at`, and both can be a dateTime.
define Events: Requested union Done

define Times: Events E return E.at

define Days: Events E return date from E.at
