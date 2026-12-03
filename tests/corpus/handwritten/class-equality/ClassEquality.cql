library ClassEquality

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

parameter O FHIR.Observation

parameter Visit FHIR.Encounter

define Same: Visit.period = Visit.period

define Equivalent: O.code ~ O.code

define Primitive: O.status = O.status

define Different: O.code != O.code

define ToNull: O.status = null

define ToInterval: Visit.period = Interval[@2020-01-01T00:00:00, @2021-01-01T00:00:00]

define ToLiteral: O.status !~ 'final'
