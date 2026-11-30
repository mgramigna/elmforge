library Tuples

define Selector: Tuple { id: 1, name: 'John' }
define Anonymous: { id: 1, name: 'John' }
define Empty: { : }
define EmptyKeyword: Tuple { : }
define Nested: Tuple { a: Tuple { b: 1 } }
define ElementAccess: Tuple { a: 1, b: 'x' }.b
define NestedAccess: Tuple { a: Tuple { b: 1 } }.a.b
define DefinitionAccess: Selector.name
define AliasAccess: ({Tuple { a: 1 }}) X return X.a
define NullElement: Tuple { id: 1, name: null }
define Equal: Tuple { id: 1, name: 'John' } = Tuple { id: 1, name: null }
define EqualReversed: Tuple { id: 1, name: null } = Tuple { id: 1, name: 'John' }
define Equivalent: Tuple { id: 1, name: 'John' } ~ Tuple { name: 'John', id: 1 }
define NotEqual: Tuple { id: 1 } != Tuple { id: 2 }
define ListOfTuples: { Tuple { a: 1 }, Tuple { a: null } }
define KeywordElement: Tuple { date: 1, asc: 2 }.asc
