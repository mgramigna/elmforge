//! How a `#DefaultComparisonPrecision` directive applies to included Libraries (CQL 2.0,
//! 03-developersguide#defaultcomparisonprecision).
//!
//! A directive with an `<inclusion behavior>` sets a [`Policy`] for every Library its own
//! includes, directly or not. The specification does not define how policies meet, so:
//!
//! - `override` and `check` hold below an included Library whatever that Library declares.
//! - A `default` policy yields to an included Library's own policy, for what that one includes. A
//!   local directive there speaks only for its own Library, so the policy still passes below it.
//! - Under `check`, a Library with another precision is an error at the `include` that reaches it.
//! - A compilation has one ELM Library per name and version. When the paths to a Library give it
//!   precisions that need different ELM, that is an error too, whether or not it is reached
//!   directly. Precisions that none of its comparisons take make no difference.
//!
//! The policies are resolved for one root over the whole graph of checked Libraries, on every
//! compile. Neither a policy nor a Diagnostic from here is ever cached, so what one root asks for
//! cannot reach another through a shared [`Cache`](crate::Cache).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashSet};

use crate::check::PrecisionUse;
use crate::diagnostic::{Code, Diagnostic};
use crate::source::{SourceId, Span, TextRange};
use crate::syntax::ast::{Inclusion, Precision};

/// One Library of the graph. The root is the first.
pub(crate) struct Node<'a> {
    pub(crate) name: &'a str,
    pub(crate) version: Option<&'a str>,
    pub(crate) source: &'a SourceId,
    pub(crate) precision: &'a PrecisionUse,
    /// Each `include` that resolved: where it is, and the Library's position in the graph.
    pub(crate) includes: &'a [(TextRange, usize)],
}

/// What the policies of one compilation decide.
#[derive(Debug, Default)]
pub(crate) struct Decided {
    pub(crate) diagnostics: Vec<Diagnostic>,
    /// Each included Library whose ELM compiling it as a root does not give, by its position in the
    /// graph, with its effective default: a policy changes its ELM, or it cannot be a root because
    /// the policies at or below it conflict until one from above replaces them. Sorted by name and
    /// version. Empty when there are Diagnostics.
    pub(crate) included: Vec<(usize, Option<Precision>)>,
}

/// The policy that a directive sets for the Libraries its own includes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Policy {
    inclusion: Inclusion,
    precision: Precision,
    /// The directive.
    from: Span,
}

/// A place in the source, ordered with the root's first, so the choice of where to report never
/// depends on the order the graph was walked in.
type Place = (bool, Span);

/// The name and version a Library declares: all that ELM identifies it by.
type Identity<'a> = (&'a str, Option<&'a str>);

/// Everything the paths to one Library give it.
#[derive(Default)]
struct Arrivals {
    /// Its positions in the graph: more than one when some `include` asks for no version.
    nodes: Vec<usize>,
    /// For each default that makes a difference, the first `include` that gives it and the
    /// directive it comes from. `None` is no default, or one that no comparison takes.
    defaults: BTreeMap<Option<Precision>, (Place, Option<Span>)>,
    /// For each `check` policy that its own directive conflicts with, the first `include`.
    conflicts: BTreeMap<Policy, (Place, (Precision, Span))>,
}

/// Applies the policies of `nodes`, a graph without cycles, from the root down.
pub(crate) fn decide(nodes: &[Node<'_>]) -> Decided {
    let sets_policy = |node: &Node<'_>| node.precision.own.is_some_and(|o| o.inclusion.is_some());
    let mut decided = Decided::default();
    if !nodes.iter().any(sets_policy) {
        return decided;
    }
    let arrivals = arrivals(nodes, 0);
    for ((name, _), arrivals) in &arrivals {
        for (policy, (place, own)) in &arrivals.conflicts {
            decided
                .diagnostics
                .push(incompatible(name, policy, place, own));
        }
        decided
            .diagnostics
            .extend(several(name, &arrivals.defaults));
    }
    if !decided.diagnostics.is_empty() {
        return decided;
    }
    for arrivals in arrivals.values() {
        let first = arrivals
            .nodes
            .iter()
            .min_by_key(|&&node| (nodes[node].source, node));
        if let (Some(&node), Some(&effective)) = (first, arrivals.defaults.keys().next())
            && (effective != own_effective(nodes[node].precision) || !compiles_alone(nodes, node))
        {
            decided.included.push((node, effective));
        }
    }
    decided
}

/// Whether the policies at and below the Library at `index` allow it to be a root. They may not
/// even when the actual root compiles, since a policy from above can replace them.
fn compiles_alone(nodes: &[Node<'_>], index: usize) -> bool {
    arrivals(nodes, index)
        .values()
        .all(|arrivals| arrivals.conflicts.is_empty() && arrivals.defaults.len() <= 1)
}

/// The default a Library compiled on its own has, if one of its comparisons takes it.
fn own_effective(precision: &PrecisionUse) -> Option<Precision> {
    precision
        .own
        .map(|own| own.precision)
        .filter(|&own| precision.takes.contains(own))
}

/// Walks every path from the Library at `root`, as far as they differ in the policy they carry.
fn arrivals<'a>(nodes: &[Node<'a>], root: usize) -> BTreeMap<Identity<'a>, Arrivals> {
    let mut found: BTreeMap<Identity<'_>, Arrivals> = BTreeMap::new();
    for (index, node) in nodes.iter().enumerate().skip(1) {
        let arrivals = found.entry((node.name, node.version)).or_default();
        arrivals.nodes.push(index);
    }
    let own = |node: &Node<'_>| {
        node.precision.own.map(|own| {
            let from = own.range.in_source(node.source);
            (own, from)
        })
    };
    let mut seen: HashSet<(usize, Option<Policy>)> = HashSet::new();
    let mut pending: Vec<(usize, Option<Policy>)> = vec![(root, None)];
    while let Some((index, inherited)) = pending.pop() {
        if !seen.insert((index, inherited.clone())) {
            continue;
        }
        let node = &nodes[index];
        let policy = passed_on(own(node), inherited);
        for &(range, target) in node.includes {
            pending.push((target, policy.clone()));
            let included = &nodes[target];
            let Some(arrivals) = found.get_mut(&(included.name, included.version)) else {
                continue;
            };
            let span = range.in_source(node.source);
            let place = (span.source != *nodes[root].source, span);
            let given = match (&policy, own(included)) {
                (None, None) => None,
                (Some(policy), Some((own, from)))
                    if policy.inclusion == Inclusion::Check
                        && policy.precision != own.precision =>
                {
                    let conflict = (place, (own.precision, from));
                    keep_first(&mut arrivals.conflicts, policy.clone(), conflict);
                    continue;
                }
                (Some(policy), own) if own.is_none() || policy.inclusion == Inclusion::Override => {
                    Some((policy.precision, policy.from.clone()))
                }
                (_, own) => own.map(|(own, from)| (own.precision, from)),
            };
            let takes = arrivals
                .nodes
                .iter()
                .fold(included.precision.takes, |takes, &node| {
                    takes.union(nodes[node].precision.takes)
                });
            let effective = given
                .as_ref()
                .map(|&(precision, _)| precision)
                .filter(|&precision| takes.contains(precision));
            let arrival = (place, given.map(|(_, from)| from));
            keep_first(&mut arrivals.defaults, effective, arrival);
        }
    }
    found
}

/// Records `value` under `key`, unless a lesser one is there.
fn keep_first<K: Ord, V: Ord>(map: &mut BTreeMap<K, V>, key: K, value: V) {
    match map.entry(key) {
        Entry::Occupied(mut first) => {
            if value < *first.get() {
                first.insert(value);
            }
        }
        Entry::Vacant(slot) => {
            slot.insert(value);
        }
    }
}

/// The policy a Library with the directive `own` gives the ones it includes, when it is itself
/// included under `inherited`.
fn passed_on(
    own: Option<(crate::check::DefaultPrecision, Span)>,
    inherited: Option<Policy>,
) -> Option<Policy> {
    if let Some(policy) = &inherited
        && policy.inclusion != Inclusion::Default
    {
        return inherited;
    }
    own.and_then(|(own, from)| {
        Some(Policy {
            inclusion: own.inclusion?,
            precision: own.precision,
            from,
        })
    })
    .or(inherited)
}

/// `name` specifies a precision that a `check` policy does not allow.
fn incompatible(
    name: &str,
    policy: &Policy,
    place: &Place,
    (found, own): &(Precision, Span),
) -> Diagnostic {
    let (wanted, found) = (policy.precision.word(), found.word());
    Diagnostic::error(
        Code::DirectivePrecisionConflict,
        place.1.clone(),
        format!("`{name}` compares at `{found}` by default, but `{wanted}` is required here"),
    )
    .with_label(policy.from.clone(), format!("requires `{wanted}`"))
    .with_label(own.clone(), format!("specifies `{found}`"))
    .with_note(
        "`check included libraries` accepts a Library with the same default comparison precision \
         or none, at any depth",
    )
}

/// Reports `defaults`, what the paths to `name` give it, when there is more than one.
fn several(
    name: &str,
    defaults: &BTreeMap<Option<Precision>, (Place, Option<Span>)>,
) -> Option<Diagnostic> {
    let described = |default: Option<Precision>| {
        default.map_or_else(
            || "none".to_owned(),
            |precision| format!("`{}`", precision.word()),
        )
    };
    let mut sorted: Vec<_> = defaults
        .iter()
        .map(|(&default, (place, from))| (place, default, from))
        .collect();
    sorted.sort_unstable();
    let [(primary, ..), _, ..] = sorted.as_slice() else {
        return None;
    };
    let all: Vec<String> = sorted.iter().map(|&(_, d, _)| described(d)).collect();
    let mut diagnostic = Diagnostic::error(
        Code::DirectivePrecisionConflict,
        primary.1.clone(),
        format!(
            "`{name}` is included with different default comparison precisions: {}",
            all.join(" and ")
        ),
    );
    for (place, default, _) in &sorted {
        if place != primary {
            let label = format!("included here with {}", described(*default));
            diagnostic = diagnostic.with_label(place.1.clone(), label);
        }
    }
    for (_, default, from) in &sorted {
        if let (Some(_), Some(from)) = (default, from) {
            let label = format!("gives {}", described(*default));
            diagnostic = diagnostic.with_label(from.clone(), label);
        }
    }
    Some(diagnostic.with_note(
        "a compilation has one ELM Library for each included Library; `override included \
         libraries` in the root Library gives them all one precision",
    ))
}
