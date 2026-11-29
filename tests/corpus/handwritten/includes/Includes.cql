library Includes version '1'

include Helpers version '1.0' called H
include Common version '2'

valueset "Labs": 'urn:oid:1.2.3' codesystems { H."LOINC" }
code "Local Glucose": '2345-7' from H."LOINC"
concept "Glucose Concept": { H."Glucose" }

define A: H.Ten
define B: H.Limit + Common.Base
define C: H.Twice(2)
define D: H.Twice(2.5)
define E: 4.triple()
define F: 1.plus(2)
define G: H."Glucose"
define I: H."LOINC"
define J: (H.Twice(1)).triple()
