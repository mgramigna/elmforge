library BeforeAfterPoint

parameter Stay Interval<DateTime>

parameter Onset Interval<DateTime>

parameter At DateTime

define IntervalBeforePoint: Onset before start of Stay

define IntervalAfterPoint: Onset after day of At

define PointBeforeInterval: end of Onset before day of Stay

define PointAfterInterval: At after Stay
