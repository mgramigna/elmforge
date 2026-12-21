//! Directives (CQL 2.0), and the one the specification defines, `DefaultComparisonPrecision`
//! (03-developersguide#directives).
//!
//! `#DefaultComparisonPrecision: '<precision>'` gives a precision to each date and time
//! comparison in this Library that names none. It is a compile-time setting: the ELM of such a
//! comparison has the `precision` it would have if the author had written it.
//!
//! The Libraries that include this one can replace its default ([`crate::policy`]), so checking
//! only reports what the Library asks for and which defaults would change it, a
//! [`PrecisionUse`]. Nothing else it finds, neither a type nor a Diagnostic, depends on the
//! default. [`CheckedLibrary::set_default_precision`] applies the effective one before lowering.
//!
//! It applies to every comparison that takes a precision, over dates and times that have that
//! precision ([`takes_default`]). The rest keep their meaning:
//!
//! - `=`, `~`, `<`, `<=`, `>`, `>=`, and `between` take no precision in CQL or in ELM.
//! - Durations, differences, and components always name theirs; it is a unit, not a comparison.
//! - A Date has no hour and a Time no day (09-b-cqlreference#before), so a default finer than a
//!   Date or coarser than a Time leaves it compared in full.
//! - List membership and inclusion compare by equality.
//!
//! Any other directive stays in the ELM and has no effect, with a warning, since a misspelled
//! `DefaultComparisonPrecision` would silently change what the Library means.

use super::{CheckedKind, CheckedLibrary, Checker, NodeKind, Tree};
use crate::catalog::OperatorName;
use crate::diagnostic::{Code, Diagnostic, Suggestion};
use crate::source::TextRange;
use crate::syntax::ast::{Directive, Inclusion, Precision};
use crate::types::{TypeId, Types};

/// What a valid `DefaultComparisonPrecision` directive gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DefaultPrecision {
    pub(crate) precision: Precision,
    /// How it applies to included Libraries; `None` when it is local.
    pub(crate) inclusion: Option<Inclusion>,
    pub(crate) range: TextRange,
}

/// What a default comparison precision means to one Library, whatever includes it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PrecisionUse {
    /// Its own directive.
    pub(crate) own: Option<DefaultPrecision>,
    /// The defaults that would change its ELM: those that a comparison without a precision takes.
    pub(crate) takes: PrecisionSet,
}

/// A set of precisions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct PrecisionSet(u8);

impl PrecisionSet {
    fn insert(&mut self, precision: Precision) {
        self.0 |= 1 << precision as u8;
    }

    pub(crate) fn contains(self, precision: Precision) -> bool {
        self.0 & (1 << precision as u8) != 0
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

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

/// The precisions dates and times can be compared at.
const COMPARISON_PRECISIONS: [Precision; 7] = [
    Precision::Year,
    Precision::Month,
    Precision::Day,
    Precision::Hour,
    Precision::Minute,
    Precision::Second,
    Precision::Millisecond,
];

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

/// Whether `kind` is a comparison of dates or times, or intervals of them, that names no
/// precision and whose values have the component `precision`.
fn takes_default(kind: &NodeKind, precision: Precision, types: &Types) -> bool {
    matches!(
        kind,
        NodeKind::Operator { name, signature, precision: None, .. }
            if takes_precision(*name)
                && !signature.is_empty()
                && signature
                    .iter()
                    .all(|&ty| has_component(types.point(ty).unwrap_or(ty), precision))
    )
}

impl CheckedLibrary {
    /// Every Checked Tree: the bodies, the parameter defaults, and the `bind` values.
    fn trees_mut(&mut self) -> impl Iterator<Item = &mut Tree> {
        let binds = self
            .includes
            .iter_mut()
            .filter_map(|include| include.bind.as_mut());
        let definitions =
            self.definitions
                .iter_mut()
                .filter_map(|definition| match &mut definition.kind {
                    CheckedKind::Expression(tree) => Some(tree),
                    CheckedKind::Parameter { default: tree, .. }
                    | CheckedKind::Function { body: tree, .. } => tree.as_mut(),
                    CheckedKind::CodeSystem { .. }
                    | CheckedKind::ValueSet { .. }
                    | CheckedKind::Code { .. }
                    | CheckedKind::Concept { .. }
                    | CheckedKind::Context { .. } => None,
                });
        binds.chain(definitions)
    }

    /// The defaults that would give some comparison a precision.
    pub(super) fn takes_precisions(&mut self, types: &Types) -> PrecisionSet {
        let mut takes = PrecisionSet::default();
        for tree in self.trees_mut() {
            for node in &tree.nodes {
                for precision in COMPARISON_PRECISIONS {
                    if takes_default(&node.kind, precision, types) {
                        takes.insert(precision);
                    }
                }
            }
        }
        takes
    }

    /// Gives each comparison without a precision `default`, if its values have that component.
    pub(crate) fn set_default_precision(&mut self, default: Precision, types: &Types) {
        for tree in self.trees_mut() {
            for node in &mut tree.nodes {
                if takes_default(&node.kind, default, types)
                    && let NodeKind::Operator { precision, .. } = &mut node.kind
                {
                    *precision = Some(default);
                }
            }
        }
    }
}

impl Checker<'_> {
    /// Checks the Library's directives and returns its own default comparison precision, if a
    /// valid one gives it.
    pub(super) fn directives(&mut self) -> Option<DefaultPrecision> {
        let library = self.library;
        let mut own = None;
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
                own = self.default_precision_directive(directive);
            }
        }
        own
    }

    /// The precision `directive`, a `DefaultComparisonPrecision`, gives; `None` once reported.
    fn default_precision_directive(&mut self, directive: &Directive) -> Option<DefaultPrecision> {
        let Some(value) = &directive.value else {
            self.invalid_directive(
                directive.range,
                "`#DefaultComparisonPrecision` needs a precision",
            );
            return None;
        };
        // The published grammar takes one string, so a string may hold the whole value.
        let clause = value.value.split_once(' ').and_then(|(word, rest)| {
            let inclusion = Inclusion::named(rest.strip_suffix(" included libraries")?)?;
            Some((word, inclusion))
        });
        let (word, inclusion) = match (clause, directive.inclusion) {
            (Some(_), Some((_, second))) => {
                self.diagnostics.push(
                    Diagnostic::error(
                        Code::DirectiveInvalid,
                        second.in_source(self.source),
                        "`#DefaultComparisonPrecision` has only one `included libraries` clause",
                    )
                    .with_label(value.range.in_source(self.source), "first given here"),
                );
                return None;
            }
            (Some((word, inclusion)), None) => (word, Some(inclusion)),
            (None, after) => (value.value.as_str(), after.map(|(inclusion, _)| inclusion)),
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
        Some(DefaultPrecision {
            precision,
            inclusion,
            range: directive.range,
        })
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
}
