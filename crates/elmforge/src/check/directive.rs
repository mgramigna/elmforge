//! Directives (CQL 2.0), and the one the specification defines, `DefaultComparisonPrecision`
//! (03-developersguide#directives).
//!
//! `#DefaultComparisonPrecision: '<precision>'` gives a precision to each date and time
//! comparison in this Library that names none. It is decided here, at compile time: the ELM of
//! such a comparison has the `precision` it would have if the author had written it. The
//! default belongs to one Library's [`Checker`], so it never reaches an included or including
//! Library.
//!
//! It applies to every comparison that takes a precision, over dates and times that have that
//! precision ([`Checker::default_precision_of`]). The rest keep their meaning:
//!
//! - `=`, `~`, `<`, `<=`, `>`, `>=`, and `between` take no precision in CQL or in ELM.
//! - Durations, differences, and components always name theirs; it is a unit, not a comparison.
//! - A Date has no hour and a Time no day (09-b-cqlreference#before), so a default finer than a
//!   Date or coarser than a Time leaves it compared in full.
//! - List membership and inclusion compare by equality.
//!
//! Any other directive stays in the ELM and has no effect, with a warning, since a misspelled
//! `DefaultComparisonPrecision` would silently change what the Library means.

use super::Checker;
use crate::catalog::OperatorName;
use crate::diagnostic::{Code, Diagnostic, Suggestion};
use crate::source::TextRange;
use crate::syntax::ast::{Directive, Precision};
use crate::types::TypeId;

const INCLUSIONS: [&str; 3] = [
    "default included libraries",
    "override included libraries",
    "check included libraries",
];

/// The precision `word` names, singular or plural.
fn precision_named(word: &str) -> Option<Precision> {
    Some(match word {
        "year" | "years" => Precision::Year,
        "month" | "months" => Precision::Month,
        "week" | "weeks" => Precision::Week,
        "day" | "days" => Precision::Day,
        "hour" | "hours" => Precision::Hour,
        "minute" | "minutes" => Precision::Minute,
        "second" | "seconds" => Precision::Second,
        "millisecond" | "milliseconds" => Precision::Millisecond,
        _ => return None,
    })
}

/// Whether `name` compares dates and times at an optional precision.
fn takes_precision(name: OperatorName) -> bool {
    matches!(
        name,
        OperatorName::SameAs
            | OperatorName::SameOrBefore
            | OperatorName::SameOrAfter
            | OperatorName::Before
            | OperatorName::After
            | OperatorName::In
            | OperatorName::Contains
            | OperatorName::ProperIn
            | OperatorName::ProperContains
            | OperatorName::Includes
            | OperatorName::IncludedIn
            | OperatorName::ProperIncludes
            | OperatorName::ProperIncludedIn
            | OperatorName::Meets
            | OperatorName::MeetsBefore
            | OperatorName::MeetsAfter
            | OperatorName::Overlaps
            | OperatorName::OverlapsBefore
            | OperatorName::OverlapsAfter
            | OperatorName::Starts
            | OperatorName::Ends
    )
}

/// Whether values of `point` have the component `precision`.
fn has_component(point: TypeId, precision: Precision) -> bool {
    match precision {
        Precision::Year | Precision::Month | Precision::Day => {
            matches!(point, TypeId::DATE | TypeId::DATE_TIME)
        }
        Precision::Hour | Precision::Minute | Precision::Second | Precision::Millisecond => {
            matches!(point, TypeId::DATE_TIME | TypeId::TIME)
        }
        Precision::Week => false,
    }
}

impl Checker<'_> {
    /// Checks the Library's directives and sets its default comparison precision, if one gives
    /// it.
    pub(super) fn directives(&mut self) {
        let library = self.library;
        let mut first: Option<&Directive> = None;
        for directive in &library.directives {
            if !directive.is_default_precision() {
                self.ignored_directive(directive);
            } else if let Some(first) = first {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::DirectiveInvalid,
                        directive.range.in_source(self.source),
                        "a Library has only one `#DefaultComparisonPrecision`",
                    )
                    .with_label(first.range.in_source(self.source), "first given here"),
                );
            } else {
                first = Some(directive);
                self.default_precision = self.default_precision_directive(directive);
            }
        }
    }

    /// The precision `directive`, a `DefaultComparisonPrecision`, gives; `None` once reported.
    fn default_precision_directive(&mut self, directive: &Directive) -> Option<Precision> {
        let Some(value) = &directive.value else {
            self.invalid_directive(
                directive.range,
                "`#DefaultComparisonPrecision` needs a precision",
            );
            return None;
        };
        // The published grammar takes one string, so a string may hold the whole value.
        let (word, inclusion) = match value.value.split_once(' ') {
            Some((word, rest)) if INCLUSIONS.contains(&rest) => (word, Some(value.range)),
            _ => (value.value.as_str(), directive.inclusion),
        };
        let precision = match precision_named(word) {
            Some(Precision::Week) => {
                self.invalid_directive(
                    value.range,
                    "Date, DateTime, and Time values cannot be compared at week precision",
                );
                return None;
            }
            Some(precision) => precision,
            None => {
                self.invalid_directive(value.range, "this is not a comparison precision");
                return None;
            }
        };
        if let Some(inclusion) = inclusion {
            self.diagnostics.push(
                Diagnostic::error(
                    Code::Unsupported,
                    inclusion.in_source(self.source),
                    "Elmforge cannot apply a default comparison precision to included Libraries \
                     yet",
                )
                .with_note("without this clause, the default applies to this Library only"),
            );
        }
        Some(precision)
    }

    fn invalid_directive(&mut self, at: TextRange, message: &str) {
        self.diagnostics.push(
            Diagnostic::error(
                Code::DirectiveInvalid,
                at.in_source(self.source),
                message.to_owned(),
            )
            .with_note(
                "use 'year', 'month', 'day', 'hour', 'minute', 'second', or 'millisecond', or its \
                 plural",
            ),
        );
    }

    fn ignored_directive(&mut self, directive: &Directive) {
        let name = &directive.name;
        let span = name.range.in_source(self.source);
        let mut diagnostic = Diagnostic::warning(
            Code::DirectiveIgnored,
            span.clone(),
            format!("Elmforge keeps `#{}` in the ELM and ignores it", name.value),
        )
        .with_note("the only directive with an effect is `#DefaultComparisonPrecision`");
        if name
            .value
            .eq_ignore_ascii_case(Directive::DEFAULT_PRECISION)
        {
            diagnostic.suggestions.push(Suggestion {
                span,
                replacement: Directive::DEFAULT_PRECISION.to_owned(),
            });
        }
        self.diagnostics.push(diagnostic);
    }

    /// The Library's default precision, if a call to `name` resolved with `params` takes it: a
    /// comparison of dates or times, or intervals of them, that have that precision.
    pub(super) fn default_precision_of(
        &self,
        name: OperatorName,
        params: &[TypeId],
    ) -> Option<Precision> {
        let precision = self.default_precision?;
        let applies = takes_precision(name)
            && params
                .iter()
                .all(|&ty| has_component(self.types.point(ty).unwrap_or(ty), precision));
        applies.then_some(precision)
    }
}
