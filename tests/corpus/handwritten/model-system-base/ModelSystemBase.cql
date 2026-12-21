library ModelSystemBase

using Test version '1.0'

define function Own(dose Test.Dose): dose.id

define function Inherited(dose Test.Dose): dose.value

define Selected: Test.Dose { id: 'a', value: 1.0, unit: 'mg' }.unit
