library FhirpathIndex

define Indexed: { 'a', 'b' }.where($index > 0)

define Selected: { 'a', 'b' }.select($index)
