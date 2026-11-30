library QueryScoping

define S: {1, 2}
define X: 'definition'

// An alias hides a newer `let` of the same name: the translator looks up every alias first.
define LetVsAlias: ({1}) X let X: 'let' return X
define NestedAlias: ({1}) X return (({'inner'}) X return X)
define InnerLetVsOuterAlias: ({1}) X return (({2}) Y let X: 'let' return X)
define OuterLetVisible: ({1}) X let L: 'outer' return (({2}) Y return L)
define SourceShadow: S S where S > 1
define AliasHidesDefinition: ({3}) X return X
define SourceSeesDefinition: (X) Y return Y
define LetSeesEarlierLet: ({1}) N let A: N + 1, B: A + 1 return B
define WithSeesPrimary: ({1}) N with ({N}) M such that M = N
define AccumulatorIsLet: ({1, 2}) N aggregate Acc starting 0: Acc + N
define AccumulatorVsAlias: ({1, 2}) Acc aggregate Acc starting 'x': Acc

define function OperandVsAlias(X Integer): ({'alias'}) X return X
define function OperandVsLet(Y Integer): ({1}) X let Y: 'let' return Y
define function OperandInQuery(Y Integer): ({1}) X return X + Y
