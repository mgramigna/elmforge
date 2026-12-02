library ModelRequired

using Derived version '1.0'
using Test version '1.0'

parameter M Derived.More
parameter L List<More>

define function Inherited(more Derived.More): more.id

define function Own(more Derived.More): more.other

define function Takes(thing Test.Thing): thing is null

define function Passes(more More): Takes(more)
