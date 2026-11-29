library Parameters version '1'

parameter "Measurement Year" Integer default 2024
parameter Threshold Decimal default 5
parameter Label default 'none'
parameter Missing Integer default null
parameter Untyped default null
parameter Counts List<Integer> default { 1, 2 }
parameter Nested List<List<String>>
private parameter Hidden Boolean
public parameter Computed Integer default -(1 + 2) * 3
parameter Messaged Integer default Message(1, false, 'c', 'Message', 'm')

define "Next Year": "Measurement Year" + 1
define Scaled: Threshold * 2
define Labelled: Label
define Both: Hidden and true
define Nest: Nested
define Count: Counts
define Unknown: Untyped
