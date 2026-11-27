library T version '1'
define function Inc(x Integer): x + 1
define private "A": Inc(2) + 3.0
define "B": List<Integer>{1, 2}
define "C": Tuple { a: 1, b: 'x' }
define "D": Interval[1, 5) contains 3
define "E": (B) X where X > 1 return distinct X
