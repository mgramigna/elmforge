library Queries

define Numbers: {3, 1, 4, 1, 5}

define SingleSource: Numbers N
define FromSingleSource: from Numbers N where N > 1
define NonListSource: (4) X return X + 1
define MultiSource: from ({1, 2}) A, ({'a', 'b'}) B
define MultiSourceReturn: from ({1, 2}) A, (3) B return A + B
define MultiSourceSingular: from (1) A, ('a') B
define LetItems: Numbers N let Twice: N * 2, Thrice: Twice + N return Thrice
define WithSuchThat: Numbers N with ({1, 2}) M such that N = M
define WithoutSuchThat: Numbers N without ({1, 2}) M such that N = M
define ManyRelationships:
  Numbers N
    with ({1, 2, 3}) A such that A = N
    without ({3}) B such that B = N
    where N < 3
define ReturnDefault: Numbers N return N
define ReturnAll: Numbers N return all N
define ReturnDistinct: Numbers N return distinct N
define AggregateStarting: Numbers N aggregate Sum starting 0: Sum + N
define AggregateNoStarting: Numbers N aggregate Sum: Coalesce(Sum, 0) + N
define AggregateDistinct: Numbers N aggregate distinct Sum starting 0: Sum + N
define AggregateAll: Numbers N aggregate all Sum starting 0: Sum + N
define AggregateStartingQuantity: ({1 'mg', 2 'mg'}) Q aggregate Total starting 0 'mg': Total + Q
define AggregateStartingString: ({'a', 'b'}) S aggregate Text starting '': Text & S
define AggregateStartingParen: Numbers N aggregate Sum starting (1 + 1): Sum + N
define SortAscending: Numbers N sort asc
define SortAscendingWord: Numbers N sort ascending
define SortDescending: Numbers N sort desc
define SortDescendingWord: Numbers N sort descending
define SortWhere: Numbers N where N > 1 sort desc
define NestedQuery: ({1, 2}) X return (({10, 20}) Y return X + Y)
define QueryInOperand: exists (Numbers N where N > 4)
define QueryAsOperand: (Numbers N where N > 4) union {7}
define QueryInList: { (4) X return X * 2 }
define QuantityInstance: Quantity { value: 5, unit: 'mg' }
define QuantityInstanceElement: Quantity { value: 5.0, unit: 'mg' }.value
define CodeInstance: Code { code: '123', system: 'http://example.org' }
