library DateTimeOverlapsPrecisionRightPossiblyStartsDuringLeftButEndsDuringLeft

define "Overlaps.DateTimeOverlapsPrecisionRightPossiblyStartsDuringLeftButEndsDuringLeft":
  Interval[DateTime(2012), DateTime(2013, 3)] overlaps Interval[DateTime(2012, 2), DateTime(2013, 2)]
