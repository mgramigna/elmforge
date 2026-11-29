library RolledOutIntervals

define "AggregateTests.RolledOutIntervals":
  ({
  				  Interval[@2012-01-01, @2012-02-28],
  				  Interval[@2012-02-01, @2012-03-31],
  				  Interval[@2012-03-01, @2012-04-30]
  				}) M
  				  aggregate R starting (null as List<Interval<Date>>): R union ({
  				    M X
  				      let S: Max({ end of Last(R) + 1 day, start of X }),
  				        E: S + Quantity{ value: duration in days of X, unit: 'days' }
  				      return Interval[S, E]
  				  })
