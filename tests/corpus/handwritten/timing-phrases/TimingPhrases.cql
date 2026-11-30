library TimingPhrases version '1.0.0'

define "SameAs": @2014-01-01 same as @2014-01-01
define "SameDayAs": @2014-01-01T10:00 same day as @2014-01-01T23:00
define "SameOrBefore": @2014-01-01 same or before @2014-01-02
define "SameMonthOrAfter": @2014-02-01 same month or after @2014-01-31
define "Before": @2014-01-01 before @2014-01-02
define "BeforeYearOf": @2014-01-01 before year of @2015-06-01
define "After": @T10:00 after @T09:00
define "AfterMinuteOf": @T10:00:30 after minute of @T09:59
define "OnOrBefore": @2014-01-01 on or before @2014-01-01
define "BeforeOrOn": @2014-01-01 before or on @2014-01-01
define "OnOrAfterDayOf": @2014-01-01T10:00 on or after day of @2014-01-01T09:00
define "AfterOrOn": @2014-01-01 after or on @2014-01-01
define "Occurs": @2014-01-01 occurs before @2014-01-02
define "OffsetBefore": @2014-01-01 3 days before @2014-01-04
define "OffsetAfterPrecision": @2014-01-04T10:00 3 days after day of @2014-01-01T23:00
define "OrMoreBefore": @2014-01-01 3 days or more before @2014-01-10
define "OrMoreAfter": @T12:00 2 hours or more after @T09:00
define "MoreThanBefore": @2014-01-01 more than 1 year before @2015-06-01
define "MoreThanAfter": @2016-01-01 more than 1 year after @2014-06-01
define "QuotedUnitOffset": @2014-01-01 7 'd' before @2014-01-08
define "Mixed": @2014-01-01 same day as @2014-01-01T10:00
define "Precedence": @2014-01-01 before @2014-01-02 = true
define "Conjunction": @2014-01-01 before @2014-01-02 and @T10 after @T09
define "Arithmetic": @2014-01-01 + 1 day same day as @2014-01-02
define "WithNow": Now() after @2014-01-01T00:00
define "Null": null same as @2014-01-01
