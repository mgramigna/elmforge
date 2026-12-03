library RetrieveStrict

using Strict

codesystem "CS": 'urn:cs'
valueset "VS": 'urn:vs'
code "C": 'c' from "CS"
concept "Co": {"C"} display 'co'

context Patient

define Age: AgeInYears()
define AgeInTime: AgeInWeeks()

define Primary: [Thing: "VS"]
define PrimaryCode: [Thing: "C"]
define PrimaryConcept: [Thing: "Co"]
define OfCode: [Thing: kind ~ "C"]
define OfCodeEqual: [Thing: kind = "C"]
define OfCodeConcept: [Thing: kind ~ "Co"]
define OfCodeSystem: [Thing: kind in "CS"]
define OfCodeList: [Thing: kind in {"C"}]
define OfCodes: [Thing: kinds in "VS"]
define OfString: [Thing: text in "VS"]
define OfInteger: [Thing: number ~ 1]
define OfValueSet: [Thing: valueSet ~ "VS"]
