library ContextReferences

using FHIR version '4.0.1'

include ContextReferencesLib called Lib

define Before: 1
define Every: Lib.InPatient
define Subjects: Lib.Patient
define Listed: Lib.ListInPatient
define Plain: Lib.Anywhere

context Patient

define Single: Before
define Values: {1, 2}
define Nothing: null
define Own: Lib.InPatient
define All: Lib.Anywhere
define function Local(x Integer): x + Single

context Unfiltered

define Singles: Single
define Flat: Values
define Nothings: Nothing
define Count: Count(Single S where S = 1)
define Later: After
define BirthDates: Patient.birthDate
define Called: Local(1)
define function InFunction(): Single

context FHIR.Patient

define Same: Single
define Subject: Patient.active
define Other: Lib.InPatient
define After: Same

context Practitioner

define OfPractitioner: Practitioner.active
define FromUnfiltered: Flat

context Device

define OfDevice: Device.id

context Encounter

define OfEncounter: Encounter.status

context RelatedPerson

define OfRelatedPerson: RelatedPerson.active

context FHIR.Unfiltered

define Encounters: [Encounter]
