library StructureMethods version '1.0.0'

// `children()`, `descendents()`, and `descendants()` lower to their own ELM nodes, typed as a
// list of the receiver's child types.
define "ChildrenOfNull": (null).children()
define "ChildrenOfInteger": 5.children()
define "ChildrenOfList": { 1, 2 }.children()
define "ChildrenOfCode": Code { code: 'a', system: 'b' }.children()
define "ChildrenOfTuple": Tuple { a: 1, b: { 2, 3 } }.children()
define "DescendentsOfNull": (null).descendents()
define "DescendantsOfInteger": 5.descendants()
