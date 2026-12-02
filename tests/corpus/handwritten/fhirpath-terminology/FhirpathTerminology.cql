library FhirpathTerminology

codesystem "CS": 'urn:cs'
valueset "VS": 'urn:vs'
code "A": 'a' from "CS"
code "B": 'b' from "CS"

define MemberOf: "A".memberOf("VS")

define MemberOfString: 'a'.memberOf("VS")

define Subsumes: "A".subsumes("B")

define SubsumedBy: "A".subsumedBy("B")
