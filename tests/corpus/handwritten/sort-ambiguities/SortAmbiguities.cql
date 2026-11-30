library SortAmbiguities

define T: {Tuple { a: 2, b: 'x' }, Tuple { a: 1, b: 'y' }}
define D: 5
define a: 'definition'

define ByColumn: T X sort by a
define ByColumns: T X sort by a desc, b asc
define ByColumnWords: T X sort by a descending, b ascending
define ByParenthesizedColumn: T X sort by (a)
define ByExpression: T X sort by Abs(a)
define ByElementOfColumn: T X return Tuple { c: Tuple { d: X.a } } sort by c.d
define ByDefinition: T X sort by D
define ByReturnedColumn: T X return Tuple { c: X.a } sort by c
define ByThis: ({3, 1, 2}) X sort by $this
define ByThisDescending: ({3, 1, 2}) X sort by $this desc
define ByThisExpression: ({3, 1, 2}) X sort by $this * -1
// `a` names a result element, so it sorts by the column, not by the definition `a`.
define ColumnBeatsDefinition: T X sort by a
// The query's result is Integer, which has no element `a`, so `a` is the definition.
define DefinitionWhenNoColumn: T X return X.a sort by Length(a)
define OuterAliasInSort: ({5}) O return (T X sort by a + O)
