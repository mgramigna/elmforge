library TypeSpecifiers

using FHIR version '4.0.1'

parameter P Choice<String, Integer>

parameter T Tuple { b String, a Choice<String, Integer>, c List<Integer> }

parameter L List<Choice<FHIR.Age, Interval<Integer>, List<String>>>

define function F(x Choice<String, Integer>, y Tuple { b String, a Integer }) returns Choice<String, Integer>: x

define As: P as Choice<String, Integer>

define Is: P is Choice<String, Integer>

define Cast: cast null as Tuple { b String, a Integer }

define Selector: List<Choice<String, Integer>> { 1, 'a' }

define Element: T.a

define Nested: L is List<Tuple { x Choice<FHIR.Age, FHIR.Quantity> }>
