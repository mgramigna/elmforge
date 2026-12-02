library ProhibitedInCriterion

using Test version '1.0'

define function F(things List<Test.Thing>): things.where(hidden = 'a')
