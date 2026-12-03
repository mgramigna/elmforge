library FhirConversions

using FHIR version '4.0.1'

include FHIRHelpers version '4.0.1'

codesystem CS: 'urn:cs'

code C: 'c' from CS

parameter O FHIR.Observation

parameter P FHIR.Patient

parameter E FHIR.Encounter

parameter Age FHIR.Age

parameter R FHIR.Ratio

parameter N FHIR.integer

parameter Positive FHIR.positiveInt

parameter D FHIR.decimal

parameter T FHIR.time

parameter Patients List<FHIR.Patient>

define function Number(x Integer): x

define ToString: O.status = 'final'

define ToStringCode: O.interpretation.text contains 'x'

define ToStringConcatenated: O.status & 'x'

define ToStringElement: { O.status, 'x' }

define ToStringIn: O.status in { 'final', 'amended' }

define ToStringCoalesced: Coalesce(O.status, 'x')

define ToStringConverted: convert O.status to String

define ToConcept: O.code ~ C

define ToCode: E.class ~ C

define ToInterval: E.period during Interval[@2020, @2021]

define ToIntervalStart: start of E.period

define ToIntervalDuration: duration in days of E.period

define ToIntervalContains: E.period includes @2020-01-01T00:00:00

define ToIntervalPromoted: @2020-01-01T00:00:00 same or before E.period

define ToIntervalList: collapse { E.period }

define ToIntervalOfQuantity: O.referenceRange X return 5 'mg' in Interval[X.low, X.high]

define ToDateTime: O.issued after @2020-01-01T00:00:00

define ToDateTimeBounds: Interval[E.period."start", E.period."end"] overlaps Interval[@2020-01-01T00:00:00, @2021-01-01T00:00:00]

define ToDateTimeList: Max({ O.issued })

define ToDateTimeOffset: O.issued + 1 day

define ToQuantity: E.length > 5 'min'

define ToQuantityOfSubtype: Age > 5 'a'

define ToDate: P.birthDate before Today()

define ToInteger: N + 1

define ToIntegerOfSubtype: Number(Positive)

define ToBoolean: if P.active then 1 else 2

define ToBooleanTest: P.active is true

define ToDecimal: D * 2.0

define ToTime: T = @T10:00

define ToRatio: R = 1:2

define Sorted: Patients X sort by birthDate

define Untouched: Patients X return X.birthDate
