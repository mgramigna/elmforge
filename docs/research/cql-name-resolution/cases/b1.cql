library B1
define D: 5
define T: { Tuple { a: 2, b: 'x' }, Tuple { a: 1, b: 'y' } }
define SortCol: T X sort by a
define SortColDesc: T X sort by a desc, b
define SortRet: T X return Tuple { c: X.a } sort by c
define SortExpr: T X sort by Abs(a)
define SortThis: ({3, 1, 2}) X sort by $this
define SortDir: ({3, 1, 2}) X sort desc
define SortOuterDef: T X sort by D
