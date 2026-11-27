library T version '1'
codesystem "cs": 'http://x'
valueset "vs": 'http://vs'
code "c": '1' from "cs"
define C1: Coalesce(1, null)
define C2: Coalesce(null, 1)
define C3: Coalesce(1, 2.0)
define D1: @2020-01-01 < @2020-01-01T10:00
define Q1: 1 + 2 'mg'
define Q2: 2 'mg' + 1.5
define L1: 1 + 2L
define K1: "c" ~ Concept { Code '1' from "cs" }
define V1: Count("vs")
define V2: ExpandValueSet("vs")
define M1: Max({1, 2.0})
define Lst: {1, 2.0, 3L}
