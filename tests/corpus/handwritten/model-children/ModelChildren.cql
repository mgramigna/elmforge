library ModelChildren

using Test version '1.0'

define function Children(thing Test.Right): thing.children()

define function OfChoice(thing Test.Thing): thing.either.children()

define function Traversed(thing Test.Right): thing.children().unit
