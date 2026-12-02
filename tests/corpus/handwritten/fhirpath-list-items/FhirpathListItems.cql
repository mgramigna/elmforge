library FhirpathListItems

define Select: { { 1 }, { 2 } }.select($this)

define Where: { { 1 }, { 2 } }.where(Count($this) > 0)
