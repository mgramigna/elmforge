library Strings version '1.0.0'

// `&` treats null as the empty string.
define "AmpersandNullLast": 'a' & null
define "AmpersandChain": 'a' & 'b' & 'c'
// `+` on Strings is concatenation; mixed with arithmetic, it binds like addition.
define "PlusChain": 'a' + 'b' + 'c'
define "PlusAndAmpersand": 'a' + 'b' & 'c'
// The indexer suffix is `Indexer`, and binds tighter than any operator.
define "IndexerSuffix": 'abc'[1]
define "IndexerOfConcatenation": ('ab' + 'c')[2]
define "IndexerExpression": 'abc'[1 + 1] & 'd'
define "IndexerNull": (null as String)[0]
define "SubstringFromIndex": Substring('abcdef', 2)
define "CombineWithSeparator": Combine({'a', null, 'b'}, ', ')
define "SplitNoSeparator": Split('a b', null)
define "LengthOfConcatenation": Length('a' & null)
define "PositionOfIndexer": PositionOf('b', 'abc'[1])
define "UpperOfLower": Upper(Lower('MiXeD'))
define "StartsWithEndsWith": StartsWith('abc', 'a') and EndsWith('abc', 'c')
define "MatchesEscapes": Matches('a.b', 'a\\.b')
define "ReplaceMatchesGroups": ReplaceMatches('ab', '(a)(b)', '$2$1')
