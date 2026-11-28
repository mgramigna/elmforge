library Statements version '1.0.0'

using System

codesystem "LOINC": 'http://loinc.org' version '2.76'
valueset "Vitals": 'http://example.org/fhir/ValueSet/vitals'
code "Heart Rate": '8867-4' from "LOINC" display 'Heart rate'
concept "Vital Codes": { "Heart Rate" } display 'Vital codes'

context Unfiltered

define function Inc(x Integer): x + 1
define fluent function double(x Integer) returns Integer: x * 2
define private "Private": Inc(1)
define public "Public": 3.double()
define "Ref": "Private" + "Public"
define "Query":
  from ({ 1, 2, 3 }) X, ({ 4, 5 }) Y
    let Z: X + Y
    where Z > 5
    return all Tuple { x: X, z: Z }
define "Sorted": ({ 3, 1, 2 }) N sort desc
define "SortedBy": ({ Tuple { a: 2 }, Tuple { a: 1 } }) T return T sort by a asc
define "SortedByExpression": ({ Tuple { a: 2 }, Tuple { a: 1 } }) T return T sort by a + 1 desc
define "With":
  ({ 1, 2, 3 }) A
    with ({ 2, 3 }) B such that A = B
    without ({ 3 }) C such that A = C
    return distinct A
define "Aggregate": ({ 1, 2, 3 }) N aggregate distinct Sum starting 0: Sum + N
define "InValueSet": Code { code: '8867-4', system: 'http://loinc.org' } in "Vitals"
define "CodeRef": "Heart Rate"
define "ConceptRef": "Vital Codes"
