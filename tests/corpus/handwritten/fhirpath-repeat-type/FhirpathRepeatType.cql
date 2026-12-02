library FhirpathRepeatType

define Repeat: { 1, 2 }.repeat($this + 1)

define RepeatLists: 5.repeat({ $this })
