library DateTimeOverlapsPrecisionRightStartsDuringLeftAndPossiblyEndsDuringLeft

define "Overlaps.DateTimeOverlapsPrecisionRightStartsDuringLeftAndPossiblyEndsDuringLeft":
  Interval[DateTime(2012, 2), DateTime(2013)] overlaps Interval[DateTime(2012, 3), DateTime(2013, 2)]
