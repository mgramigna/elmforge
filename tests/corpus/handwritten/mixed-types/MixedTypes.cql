library MixedTypes

using FHIR version '4.0.1'

parameter Encounters List<FHIR.Encounter>

parameter Observations List<FHIR.Observation>

parameter Ages List<FHIR.Age>

parameter Visit FHIR.Encounter

parameter O FHIR.Observation

parameter Choices List<Choice<Integer, String>>

define If: if true then 1 else 'a'

define Case: case when true then 1 when false then 'a' else null end

define IfChoice: if true then O.value else O.code

define Union: { 1 } union { 'a' }

define Intersect: { 1 } intersect { 'a' }

define Except: { 1 } except { 'a' }

define UnionOfNumbers: { 1 } union { 1.0 }

define UnionOfUnion: ({ 1 } union { 'a' }) union { true }

define UnionWithChoice: Choices union { 3 }

define UnionOfChoices: Choices union Choices

define UnionOfSubtype: Ages union { Visit.length }

define UnionOfResources: Encounters union Observations

define Queried: (Encounters union Observations) X where X is FHIR.Encounter return X.id

define Chain: Encounters union Observations union Encounters union Observations

define Four: { 1 } union { 2 } union { 3 } union { 4 }

define Five: { 1 } union { 2 } union { 3 } union { 4 } union { 5 }

define Intersections: { 1 } intersect { 2 } intersect { 3 } intersect { 4 }

define Exceptions: { 1 } except { 2 } except { 3 } except { 4 }

define Grouped: { 1 } union ({ 2 } union { 3 }) union { 4 } union { 5 }
