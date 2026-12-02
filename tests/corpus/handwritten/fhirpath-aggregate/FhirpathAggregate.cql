library FhirpathAggregate

define Sum: { 1, 2 }.aggregate($this + $total, 0)

define Count: { 'a', 'b' }.aggregate($total + 1, 0)

define Last: { 1, 2 }.aggregate($this)
