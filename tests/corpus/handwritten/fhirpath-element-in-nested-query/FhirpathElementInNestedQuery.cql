library FhirpathElementInNestedQuery

define Where: { Tuple { a: 1 } }.where(exists (({ 1 }) X where a > 0))
