library Terminology version '1.0.0'

codesystem "LOINC": 'http://loinc.org' version '2.70'
codesystem SNOMED: 'http://snomed.info/sct'
valueset "Diabetes": 'urn:oid:2.16.840.1.113883.3.464.1003.103.12.1001' version '20240101'
  codesystems { "LOINC", SNOMED }
valueset Plain: 'urn:oid:1.2.3'
code "Glucose": '2345-7' from "LOINC" display 'Glucose [Mass/volume] in Serum or Plasma'
private code Fasting: '1558-6' from "LOINC"
concept "Glucose Tests": { "Glucose", Fasting } display 'Glucose tests'

define CS: "LOINC"
define VS: "Diabetes"
define C: "Glucose"
define K: "Glucose Tests"
define P: Plain
