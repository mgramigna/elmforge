library C5
define WithSourceRefsOuter: ({1, 2}) X with ({X}) Y such that X = Y return X
define NestedOuterAlias: ({1, 2}) X return (({3}) Y return X + Y)
define DupAlias: from ({1}) A, ({'s'}) A
