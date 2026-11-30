library IntervalOperators

parameter Period Interval<DateTime> default Interval[@2014-01-01T00:00:00, @2015-01-01T00:00:00)
parameter Counts Interval<Integer>

define function Widen(I Interval<Decimal>): Interval[start of I - 1, end of I + 1]

define Converted: Counts = Interval[1.0, 2.0]
define ConvertedCall: Widen(Counts)
define ConvertedSelector: Widen(Interval[1, 3))
define Cast: null as Interval<Integer>
define Long: Interval[1L, 3L] contains 2L
define Measured: Interval[1 'mg', 3 'mg'] overlaps Interval[2 'mg', 4 'mg']
define Within: @2014-06-01T00:00:00 within 3 days of start Period
define ProperlyWithin: Period starts properly within 1 month of Period
define OrLess: @2014-06-01T00:00:00 3 days or less on or before end Period
define LessThan: @2014-06-01T00:00:00 less than 3 days after start Period
define OrMore: Period ends 1 year or more after start Period
define Exactly: Period starts 1 day before start Period
define Offsets: Period occurs 2 days after Period
define Bounded: Period starts same day as start Period
define BoundedOrBefore: Period ends same or before end Period
define StartsDuring: Period starts during day of Period
define OccursIncluded: Period occurs properly included in Period
define IncludesEnd: Period includes end Period
define InPrecision: @2014-06-01T00:00:00 in day of Period
define ContainsPrecision: Period contains month of @2014-06-01T00:00:00
define Durations: duration in days of Period
define Differences: difference in months of Period
define Starts: Period starts day of Period
define Ends: Period ends Period
define MeetsAt: Period meets before day of Period
define OverlapsAt: Period overlaps after hour of Period
define Sized: Size(Counts)
define Point: point from Counts
define Widths: width of Counts + 1
define Expanded: expand { Counts } per 2
define ExpandedPrecision: expand Period per month
define Collapsed: collapse { Counts, Interval[5, 7] } per 1 '1'
define SetOperators: (Counts union Interval[3, 5]) intersect (Counts except Interval[4, 4])
define Equality: Counts = Interval[1, 2] and Counts ~ Interval(null, 2]
define Promoted: @2014-06-01T00:00:00 on or after Period
define BeforeIntervals: Period before Interval[@2016-01-01T00:00:00, @2017-01-01T00:00:00]
