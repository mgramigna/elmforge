library A5
define LetVsAlias: ({1}) X let X: 'let' return X
define NestedAlias: ({1}) X return (({'inner'}) X return X)
define InnerLetVsOuterAlias: ({1}) X return (({2}) Y let X: 'let' return X)
define function F(X Integer): ({'alias'}) X return X
define function G(Y Integer): ({1}) X let Y: 'let' return Y
