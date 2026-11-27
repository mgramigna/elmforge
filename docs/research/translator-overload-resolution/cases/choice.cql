library T version '1'
valueset "vs": 'http://vs'
define function f(x System.Vocabulary): 'vocab'
define function f(x Integer): 'int'
define function g(x Integer): 'int'
define function g(x String): 'str'
define Ch: if true then "vs" else 1
define F1: f(Ch)
define Ch2: if true then 1 else 'a'
define G1: g(Ch2)
define A1: Ch2 + 1
define L1: Length(Ch2)
define E1: Ch2 = Ch2
