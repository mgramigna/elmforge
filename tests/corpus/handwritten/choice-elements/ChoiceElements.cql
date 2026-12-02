library ChoiceElements

using Test version '1.0'

define function Either(thing Test.Thing): thing.either

define function DifferentTypes(thing Test.Thing): thing.either.value

define function DifferentLists(thing Test.Thing): thing.either.values

define function OneAlternative(thing Test.Thing): thing.either.only

define function SameType(thing Test.Thing): thing.either.shared

define function Inherited(thing Test.Thing): thing.either.id

define function ChoiceOfChoice(thing Test.Thing): thing.either.inner

define function Through(thing Test.Thing): thing.either.inner.code

define function Listed(thing Test.Thing): thing.eithers.value

define function ListedLists(thing Test.Thing): thing.eithers.values

define function ListedOne(thing Test.Thing): thing.eithers.only

define function Nested(thing Test.Thing): thing.others.others.eithers.inner

define function SystemClasses(thing Test.Thing): thing.simple.value

define function SystemElements(thing Test.Thing): thing.simple.numerator.unit

define function Where(thing Test.Thing): thing.eithers.where(shared = 'a')

define function Select(thing Test.Thing): thing.eithers.select(value)

define function Cast(thing Test.Thing): (thing.either as Test.Left).only

define function As(thing Test.Thing): thing.either.as(Left).only

define function OfType(thing Test.Thing): thing.eithers.ofType(Left).only

define Selected: Test.Thing { either: Test.Left { only: 1 }, simple: 1 }

define SelectedList: Test.Thing { eithers: { Test.Left { only: 1 }, Test.Left { only: 2 } } }
