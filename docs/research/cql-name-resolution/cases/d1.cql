library D1
define WhereThis: {1, 2, 3}.where($this > 1)
define WhereImplicitProp: { Tuple { a: 1 } }.where(a > 0)
define SelectProp: { Tuple { a: 1 } }.select(a)
define Prop1: Tuple { a: Tuple { b: 1 } }.a.b
define DefProp: T.a
define T: Tuple { a: 1 }
define AliasProp: ({ Tuple { a: Tuple { b: 1 } } }) X return X.a.b
define ListTraverse: { Tuple { a: 1 } }.a
define ThisOutside: ({1}) X return $this
