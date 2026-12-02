library ProhibitedOverridden

using Test version '1.0'

define function Shown(thing Test.Thing): thing.shown

define function Widened(thing Test.Thing): thing.widened

define function Narrowed(base Test.Base): base.narrowed

define function Either(thing Test.Thing): thing.either.shown

define Selected: Test.Thing { shown: 'a', widened: 'b' }
