library C1
define W: ({1, 2}) X with ({2}) Y such that X = Y return X
define LetChain: ({1}) X let a: X + 1, b: a + 1 return b
define Agg: ({1, 2, 3}) N aggregate R starting 0: R + N
define AggNoStart: ({1, 2, 3}) N aggregate R: Coalesce(R, 0) + N
define Multi: from ({1}) A, ({2}) B return A + B
define MultiDefault: from ({1}) A, ({2}) B
define SourceShadow: S S where S > 1
define S: {1, 2}
define Singular: (5) X return X + 1
