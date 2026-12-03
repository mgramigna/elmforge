library TimingPeriod

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter Visit FHIR.Encounter

parameter Result FHIR.Observation

// A Period is an interval in a timing phrase.
define Offset: Visit.period 1 day before @2020-01-01T00:00:00

define Promoted: Result.issued same or before Visit.period
