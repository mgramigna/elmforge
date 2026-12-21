//! Overload resolution (ADRs 0008 and 0010) uses the catalog entries available in the
//! selected Language Version, the in-scope conversions, the operator name and argument types.
//!
//! Each candidate is scored by summing, over its operands, the cost of the cheapest implicit
//! conversion from the argument to the parameter: Exact 0, Subtype 1, Compatible 2 (an `Any`
//! argument, or a value of one of a choice's alternatives, cast with `As`), Cast 3 (a choice cast to
//! what some of its alternatives are), simple conversion 4, class conversion 5. A choice none of
//! whose alternatives has the parameter type converts each that can, at 3 plus the cheapest of them;
//! a value that converts to an alternative of a choice costs 3 plus that conversion. A Model Info's
//! conversion applies to its source type's subtypes too; the one from the nearest type is used. A list
//! converts to another list element by element, as the translator's list conversion does: 4 for a simple element
//! type, else 5, plus the element conversion's cost. An interval converts to another interval
//! point by point, scored the same way. List promotion and demotion, and interval promotion and
//! demotion, are never candidates. The lowest total wins; a tie goes to the lower summed type precedence of the
//! parameters, and a remaining tie is ambiguous.
//!
//! A generic candidate binds `T` symmetrically: `Any` arguments never bind it while a concrete
//! argument exists, and `T` is the one type that every concrete argument reaches most cheaply.
//! An overload the spec types by its first operand (`Coalesce`) binds `T` from that operand
//! alone, unless a later operand cannot reach that type. A choice argument may bind `T` to itself or
//! to any of its alternatives, and an argument that converts to an interval binds `T` through it; the
//! binding with the lowest total wins. A class overload binds `T` only to a class type, and a choice
//! overload binds it to the flattened union of its arguments, all choices. A tuple overload (`Equal`, `Equivalent`) binds it only to a tuple type, as the
//! translator does: to the first operand's, widened to a later operand's when that is a supertype. Nothing is cached, so definition order never changes a resolution.
//!
//! A conversion that a Library declares (CQL 2.0) applies only where nothing resolves without one, so
//! declaring it never changes the meaning of what compiled before ([`Env::prefer_undeclared`]). Among
//! the interpretations that need one, those that need the fewest come first, and then each scores as
//! a Model Info's conversion does.

use std::sync::Arc;

use crate::LanguageVersion;
use crate::catalog::{Catalog, Generic, Kind, Operator, OperatorName, Param};
use crate::model::{DeclaredConversion, DeclaredConversions, Model, ModelConversion};
use crate::types::{TypeId, Types};

const EXACT: u32 = 0;
const SUBTYPE: u32 = 1;
const COMPATIBLE: u32 = 2;
const CAST: u32 = 3;
const SIMPLE_CONVERSION: u32 = 4;
const CLASS_CONVERSION: u32 = 5;
/// Added for each conversion that a Library declares: more than any sum of the others, so that the
/// number of those counts first.
const DECLARED_CONVERSION: u32 = 1 << 16;

/// What a call resolves against: the System Catalog, and the conversions of the Models in scope.
#[derive(Clone, Copy)]
pub(crate) struct Env<'a> {
    pub(crate) catalog: &'static Catalog,
    pub(crate) types: &'a Types,
    /// The Models the Library uses, whose conversions apply.
    pub(crate) models: &'a [Arc<Model>],
    /// The conversions that the Library and those it includes declare (CQL 2.0), no two between
    /// the same types unless that is reported. `None` when there are none, or none may apply.
    pub(crate) conversions: Option<&'a DeclaredConversions>,
    /// The compilation's Language Version: overloads it does not have are never candidates (ADR
    /// 0010).
    pub(crate) version: LanguageVersion,
}

/// A conversion by a function.
#[derive(Debug, Clone, Copy)]
pub(crate) enum FunctionConversion<'a> {
    Model(&'a ModelConversion),
    Declared(&'a DeclaredConversion),
}

impl FunctionConversion<'_> {
    /// The type that it converts from.
    pub(crate) fn from(self) -> TypeId {
        match self {
            Self::Model(conversion) => conversion.from,
            Self::Declared(conversion) => conversion.from,
        }
    }
}

impl<'a> Env<'a> {
    /// This without any declared conversion.
    pub(crate) fn undeclared(self) -> Self {
        Self {
            conversions: None,
            ..self
        }
    }

    /// What `find` gives without any declared conversion, else what it gives with them: declaring
    /// one never changes what has a meaning without it (ADR 0008).
    pub(crate) fn prefer_undeclared<T>(self, find: impl Fn(Self) -> Option<T>) -> Option<T> {
        find(self.undeclared()).or_else(|| self.conversions.and_then(|_| find(self)))
    }

    /// The conversion by a function that applies implicitly to `from`, from it or the nearest of
    /// its supertypes to exactly `to`. A Model Info's needs no declaration, so it comes first.
    pub(crate) fn function_conversion(
        self,
        from: TypeId,
        to: TypeId,
    ) -> Option<FunctionConversion<'a>> {
        if let Some(model) = self.model_conversion(from, to) {
            return Some(FunctionConversion::Model(model));
        }
        self.declared_conversion(from, to, true)
            .map(FunctionConversion::Declared)
    }

    /// Whether `a` and `b` are one type to a conversion: tuple types with their elements in another
    /// order are.
    pub(crate) fn is_same(self, a: TypeId, b: TypeId) -> bool {
        a == b || !a.is_named() && self.is_subtype(a, b) && self.is_subtype(b, a)
    }

    /// Whether `a` is a proper subtype of `b`. Tuple types with their elements in another order are
    /// subtypes of each other.
    fn is_nearer(self, a: TypeId, b: TypeId) -> bool {
        self.is_subtype(a, b) && !self.is_subtype(b, a)
    }

    /// The declared conversion from `from`, or the nearest of its supertypes, to exactly `to`; of
    /// those that apply implicitly, if `implicit`, else also those only for a `convert`. `None` when
    /// none of several is the nearest, as only the supertypes of a choice may have it.
    pub(crate) fn declared_conversion(
        self,
        from: TypeId,
        to: TypeId,
        implicit: bool,
    ) -> Option<&'a DeclaredConversion> {
        self.conversions?;
        let applicable = move || {
            self.declared_conversions(from).filter(move |conversion| {
                (conversion.implicit || !implicit) && self.is_same(conversion.to, to)
            })
        };
        let mut candidates = applicable();
        let first = candidates.next()?;
        let nearest = candidates.fold(first, |nearest, conversion| {
            if self.is_nearer(conversion.from, nearest.from) {
                conversion
            } else {
                nearest
            }
        });
        applicable()
            .all(|other| other.from == nearest.from || self.is_nearer(nearest.from, other.from))
            .then_some(nearest)
    }

    /// Every declared conversion from `from` or one of its supertypes.
    fn declared_conversions(self, from: TypeId) -> impl Iterator<Item = &'a DeclaredConversion> {
        let declared = self.conversions.into_iter();
        // A named type's supertypes are its bases. Those of a structured type have the same
        // structure, but a choice may be a subtype of any type.
        declared.flat_map(move |declared| {
            let bases = std::iter::successors(from.is_named().then_some(from), move |&ty| {
                self.types.base(self.catalog, ty)
            });
            let of_named = bases.flat_map(move |ty| declared.like(ty).map(|(_, c)| c));
            let others = if from.is_named() { &[] } else { declared.all() };
            let others = others.iter();
            of_named.chain(others.filter(move |c| self.is_subtype(from, c.from)))
        })
    }

    /// `ty` and its base types, nearest first, if it is a type of a Model.
    fn model_bases(self, ty: TypeId) -> impl Iterator<Item = TypeId> + use<'a> {
        let first = (ty.is_model() && !self.models.is_empty()).then_some(ty);
        std::iter::successors(first, move |&ty| self.types.base(self.catalog, ty))
    }

    /// The Model Info conversion from `from`, or the nearest of its base types, to exactly `to`.
    fn model_conversion(self, from: TypeId, to: TypeId) -> Option<&'a ModelConversion> {
        self.model_conversions(from)
            .find(|conversion| conversion.to == to)
    }

    fn model_conversions(self, from: TypeId) -> impl Iterator<Item = &'a ModelConversion> {
        self.model_bases(from).flat_map(move |ty| {
            self.models
                .iter()
                .flat_map(move |model| model.conversions(ty))
        })
    }

    /// Every type `from` converts to implicitly.
    fn conversion_targets(self, from: TypeId) -> impl Iterator<Item = TypeId> {
        let model = self.model_conversions(from);
        self.catalog
            .conversion_targets(from)
            .chain(model.map(|conversion| conversion.to))
            .chain(self.declared_targets(from))
    }

    /// Every type `from` converts to implicitly by a declared conversion.
    fn declared_targets(self, from: TypeId) -> impl Iterator<Item = TypeId> {
        self.declared_conversions(from)
            .filter(|conversion| conversion.implicit)
            .map(|conversion| conversion.to)
    }

    /// The point type of the interval that a value of type `ty`, which is not one, converts to.
    /// `None` when declared conversions give more than one, as none of them comes first.
    pub(crate) fn interval_target(self, ty: TypeId) -> Option<TypeId> {
        let undeclared = self.undeclared().interval_targets(ty).next();
        undeclared.or_else(|| {
            self.conversions?;
            let mut points = self.interval_targets(ty);
            let first = points.next()?;
            points.all(|ty| ty == first).then_some(first)
        })
    }

    /// The point type of each interval that a value of type `ty`, which is not one, converts to.
    pub(crate) fn interval_targets(self, ty: TypeId) -> impl Iterator<Item = TypeId> {
        self.conversion_targets(ty)
            .filter_map(move |target| self.types.point(target))
    }

    fn is_subtype(self, sub: TypeId, sup: TypeId) -> bool {
        self.types.is_subtype(self.catalog, sub, sup)
    }
}

/// How an argument reaches its parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Conversion {
    /// The argument already has the parameter type, or a subtype of it.
    None,
    /// A cast to the parameter type: of an `Any` argument, of a value to a choice that has its
    /// type among the alternatives, or of a choice to what some of its alternatives are.
    As,
    /// An implicit conversion operator.
    Operator(OperatorName),
    /// A Model Info's conversion, or one that a Library declares: [`Env::function_conversion`].
    Function,
    /// A list converted element by element; each element converts implicitly to the target's
    /// element type.
    List,
    /// An interval converted point by point; each bound converts implicitly to the target's
    /// point type.
    Interval,
    /// A choice, each of whose alternatives that converts implicitly is converted.
    Narrow,
    /// A value converted implicitly to this alternative of a choice: the first it converts to, or,
    /// when only declared conversions do, the cheapest.
    Widen(TypeId),
    /// A value that declared conversions convert to several alternatives of a choice equally well:
    /// [`tied_alternatives`]. That is an error.
    Tied,
}

/// The chosen overload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolution {
    /// The parameter types, with `T` bound.
    pub(crate) params: Vec<TypeId>,
    pub(crate) result: TypeId,
    /// One per argument.
    pub(crate) conversions: Vec<Conversion>,
    /// The summed conversion cost, lower is better.
    pub(crate) score: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Outcome {
    Resolved(Resolution),
    /// No overload accepts the arguments.
    NoMatch,
    /// Several overloads tie; their bound parameter types.
    Ambiguous(Vec<Vec<TypeId>>),
}

/// The candidates that tie for the lowest score and precedence so far.
#[derive(Default)]
struct Best(Vec<(u32, u32, Resolution)>);

impl Best {
    fn add(&mut self, env: Env<'_>, resolution: Resolution) {
        let score = resolution.score;
        let precedence = resolution
            .params
            .iter()
            .map(|&param| env.types.precedence(env.catalog, param))
            .sum();
        match self.0.first() {
            Some(&(lowest, lowest_precedence, _))
                if (score, precedence) > (lowest, lowest_precedence) => {}
            Some(&(lowest, lowest_precedence, _))
                if (score, precedence) == (lowest, lowest_precedence) =>
            {
                // A generic overload may bind to the types of one that is not generic.
                if self.0.iter().all(|(_, _, r)| r.params != resolution.params) {
                    self.0.push((score, precedence, resolution));
                }
            }
            _ => self.0 = vec![(score, precedence, resolution)],
        }
    }
}

/// Resolves a call to `name` with arguments of type `args` among the overloads that the Language
/// Version has. No argument may be the error type.
pub(crate) fn resolve(env: Env<'_>, name: OperatorName, args: &[TypeId]) -> Outcome {
    let resolved = env.prefer_undeclared(|env| {
        let mut best = Best::default();
        for operator in env.catalog.overloads_in(name, env.version) {
            if operator.params.len() == args.len() {
                candidate(env, operator, args, &mut best);
            }
        }
        let Best(mut best) = best;
        if best.len() > 1 {
            return Some(Outcome::Ambiguous(
                best.into_iter().map(|(_, _, r)| r.params).collect(),
            ));
        }
        let (_, _, resolution) = best.pop()?;
        Some(Outcome::Resolved(resolution))
    });
    resolved.unwrap_or(Outcome::NoMatch)
}

/// The later Language Version under which a call to `name` that matches nothing resolves, if
/// there is one (ADR 0010). An ambiguous call is no more valid there, so it never counts.
pub(crate) fn resolves_in_later_version(
    env: Env<'_>,
    name: OperatorName,
    args: &[TypeId],
) -> Option<LanguageVersion> {
    let later = match env.version {
        LanguageVersion::V1_5 => LanguageVersion::V2_0,
        LanguageVersion::V2_0 => return None,
    };
    let newer = Env {
        version: later,
        ..env
    };
    matches!(resolve(newer, name, args), Outcome::Resolved(_)).then_some(later)
}

/// Adds `operator` to `best`, once for each type its `T` may bind to, if every argument reaches
/// its parameter.
fn candidate(env: Env<'_>, operator: &Operator, args: &[TypeId], best: &mut Best) {
    match operator.generic {
        Generic::No => {
            instantiate_with(env, operator, args, None, best);
        }
        Generic::FirstOperand => {
            let Some((_, &first)) = operator
                .params
                .iter()
                .zip(args)
                .find(|(param, _)| param.mentions_t())
            else {
                return;
            };
            let Some(found) = binds(env.undeclared(), operator.params[0], first) else {
                first_by_declared(env, operator, args, first, best);
                return;
            };
            let first = match found {
                Binds::Nothing => TypeId::ANY,
                Binds::To(ty) => ty,
                // The argument's own type, or the first type it converts to.
                Binds::OneOf(types) => types.first().copied().unwrap_or(TypeId::ANY),
            };
            // A later operand may have a type that the first converts to, but not the reverse.
            if !instantiate_with(env, operator, args, Some(first), best) {
                symmetric(env, operator, args, best);
            }
        }
        _ => symmetric(env, operator, args, best),
    }
}

/// Adds an overload that binds `T` from its first operand to `best`, for a `first` argument that
/// reaches it only by declared conversions: with each type they give, as none comes first.
fn first_by_declared(
    env: Env<'_>,
    operator: &Operator,
    args: &[TypeId],
    first: TypeId,
    best: &mut Best,
) {
    if env.conversions.is_none() {
        return;
    }
    let bounds = match binds(env, operator.params[0], first) {
        Some(Binds::To(ty)) => vec![ty],
        Some(Binds::OneOf(types)) => types,
        Some(Binds::Nothing) | None => return,
    };
    for bound in bounds {
        instantiate_with(env, operator, args, Some(bound), best);
    }
}

/// Adds `operator` to `best` with `T` bound from every argument at once.
fn symmetric(env: Env<'_>, operator: &Operator, args: &[TypeId], best: &mut Best) {
    let mut concrete = Vec::new();
    let mut one_of: Vec<Vec<TypeId>> = Vec::new();
    for (&param, &arg) in operator.params.iter().zip(args) {
        match binds(env, param, arg) {
            None => return,
            Some(Binds::Nothing) => {}
            Some(Binds::To(ty)) => concrete.push(ty),
            Some(Binds::OneOf(types)) => one_of.push(types),
        }
    }
    if operator.generic == Generic::Choice {
        // Only a choice argument binds `T` to one of several types.
        if concrete.is_empty()
            && !one_of.is_empty()
            && let Some(union) = env.types.choice(env.catalog, one_of.into_iter().flatten())
        {
            instantiate_with(env, operator, args, Some(union), best);
        }
        return;
    }
    let allowed = |ty: TypeId| match operator.generic {
        Generic::Class => env.types.kind(env.catalog, ty) == Some(Kind::Class),
        Generic::Tuple => env.types.elements(ty).is_some(),
        _ => true,
    };
    // Two operands of other types could both convert to a class, such as Quantity, but its own
    // overload would win then.
    let has_class = |ty: &TypeId| env.types.kind(env.catalog, *ty) == Some(Kind::Class);
    if operator.generic == Generic::Class
        && !concrete.iter().any(has_class)
        && !one_of.iter().flatten().any(has_class)
    {
        return;
    }
    if one_of.is_empty() {
        let bound = if operator.generic == Generic::Tuple {
            tuple_bound(env, &concrete)
        } else {
            common_type(env, &concrete, true)
        };
        if let Some(bound) = bound.filter(|&ty| allowed(ty)) {
            instantiate_with(env, operator, args, Some(bound), best);
        }
        return;
    }
    let mut candidates: Vec<TypeId> = concrete
        .into_iter()
        .chain(one_of.into_iter().flatten())
        .flat_map(|ty| std::iter::once(ty).chain(env.conversion_targets(ty)))
        .filter(|&ty| allowed(ty))
        .collect();
    candidates.sort_unstable();
    candidates.dedup();
    for bound in candidates {
        instantiate_with(env, operator, args, Some(bound), best);
    }
}

/// Adds `operator` with `T` as `bound` to `best`, unless some argument cannot reach its
/// parameter. Returns whether it did.
fn instantiate_with(
    env: Env<'_>,
    operator: &Operator,
    args: &[TypeId],
    bound: Option<TypeId>,
    best: &mut Best,
) -> bool {
    let Some(params) = operator
        .params
        .iter()
        .map(|&param| instantiate(env.types, param, bound))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let Some((score, conversions)) = score(env, args, &params) else {
        return false;
    };
    // Most candidates lose, and are not kept.
    if best.0.first().is_some_and(|&(lowest, ..)| score > lowest) {
        return true;
    }
    let Some(result) = instantiate(env.types, operator.result, bound) else {
        return false;
    };
    best.add(
        env,
        Resolution {
            params,
            result,
            conversions,
            score,
        },
    );
    true
}

/// The summed cost and the conversion of each argument to its parameter; `None` when one cannot
/// reach it.
fn score(env: Env<'_>, args: &[TypeId], params: &[TypeId]) -> Option<(u32, Vec<Conversion>)> {
    let mut score = 0;
    let mut conversions = Vec::new();
    for (&arg, &param) in args.iter().zip(params) {
        // Nothing is allocated for a candidate whose first argument does not match.
        let (cost, conversion) = convert(env, arg, param)?;
        if conversions.is_empty() {
            conversions.reserve_exact(args.len());
        }
        score += cost;
        conversions.push(conversion);
    }
    Some((score, conversions))
}

/// The user-defined overload a call chose, by its position among the candidates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Chosen {
    pub(crate) index: usize,
    /// One per argument.
    pub(crate) conversions: Vec<Conversion>,
    pub(crate) score: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Choice {
    Resolved(Chosen),
    NoMatch,
    /// Several candidates tie; their positions.
    Ambiguous(Vec<usize>),
}

/// Resolves a call with arguments of type `args` among user-defined overloads with the given
/// parameter types, scored exactly as System operators are. No argument may be the error type.
pub(crate) fn resolve_signatures(
    env: Env<'_>,
    candidates: &[&[TypeId]],
    args: &[TypeId],
) -> Choice {
    env.prefer_undeclared(|env| signatures_in(env, candidates, args))
        .unwrap_or(Choice::NoMatch)
}

/// As [`resolve_signatures`], with whatever conversions `env` has; `None` when nothing matches.
fn signatures_in(env: Env<'_>, candidates: &[&[TypeId]], args: &[TypeId]) -> Option<Choice> {
    let mut best: Vec<(u32, u32, Chosen)> = Vec::new();
    for (index, params) in candidates.iter().enumerate() {
        if params.len() != args.len() {
            continue;
        }
        let Some((score, conversions)) = score(env, args, params) else {
            continue;
        };
        let precedence = params
            .iter()
            .map(|&p| env.types.precedence(env.catalog, p))
            .sum();
        let chosen = Chosen {
            index,
            conversions,
            score,
        };
        match best.first() {
            Some(&(lowest, lowest_precedence, _))
                if (score, precedence) > (lowest, lowest_precedence) => {}
            Some(&(lowest, lowest_precedence, _))
                if (score, precedence) == (lowest, lowest_precedence) =>
            {
                best.push((score, precedence, chosen));
            }
            _ => best = vec![(score, precedence, chosen)],
        }
    }
    if best.len() > 1 {
        return Some(Choice::Ambiguous(
            best.into_iter().map(|(_, _, c)| c.index).collect(),
        ));
    }
    best.pop().map(|(_, _, chosen)| Choice::Resolved(chosen))
}

/// What an argument says about `T`.
enum Binds {
    /// `T` must be this type.
    To(TypeId),
    /// `T` may be one of several types: a choice or one of its alternatives, or what the argument
    /// converts to.
    OneOf(Vec<TypeId>),
    /// Nothing: the parameter has no `T`, or the argument is `Any`, which converts to anything.
    Nothing,
}

/// What `arg` binds `T` to through `param`, or `None` when its shape can never match.
fn binds(env: Env<'_>, param: Param, arg: TypeId) -> Option<Binds> {
    match param {
        Param::Type(_) => Some(Binds::Nothing),
        Param::T | Param::List(_) | Param::Interval(_) if arg == TypeId::ANY => {
            Some(Binds::Nothing)
        }
        Param::T => Some(match env.types.alternatives(arg) {
            Some(alternatives) => Binds::OneOf(
                std::iter::once(arg)
                    .chain(alternatives.iter().copied())
                    .collect(),
            ),
            None => Binds::To(arg),
        }),
        Param::List(_) | Param::Interval(_) => {
            if let Some(binds) = inner_binds(env, param, arg) {
                return Some(binds);
            }
            // Through an alternative of a choice, or a conversion to a list or interval.
            let alternatives = env.types.alternatives(arg);
            let mut found = Vec::new();
            for &from in alternatives.as_deref().unwrap_or(&[arg]) {
                for ty in std::iter::once(from).chain(env.conversion_targets(from)) {
                    if let Some(Binds::To(bound)) = inner_binds(env, param, ty)
                        && !found.contains(&bound)
                    {
                        found.push(bound);
                    }
                }
            }
            match found.as_slice() {
                [] => None,
                &[only] => Some(Binds::To(only)),
                _ => Some(Binds::OneOf(found)),
            }
        }
    }
}

/// What the element or point type of `arg`, a list or interval like `param`, binds `T` to. A
/// choice there binds `T` only to itself.
fn inner_binds(env: Env<'_>, param: Param, arg: TypeId) -> Option<Binds> {
    let (inner, ty) = match param {
        Param::List(inner) => (*inner, env.types.element(arg)?),
        Param::Interval(inner) => (*inner, env.types.point(arg)?),
        Param::T | Param::Type(_) => return None,
    };
    match inner {
        Param::T if ty != TypeId::ANY => Some(Binds::To(ty)),
        _ => binds(env, inner, ty),
    }
}

/// `param` with `T` replaced by `bound`.
fn instantiate(types: &Types, param: Param, bound: Option<TypeId>) -> Option<TypeId> {
    match param {
        Param::Type(ty) => Some(ty),
        Param::T => bound,
        Param::List(inner) => {
            let element = instantiate(types, *inner, bound)?;
            Some(types.list(element))
        }
        Param::Interval(inner) => {
            let point = instantiate(types, *inner, bound)?;
            Some(types.interval(point))
        }
    }
}

/// How `from` converts implicitly to `to`, if it does.
pub(crate) fn implicit(env: Env<'_>, from: TypeId, to: TypeId) -> Option<Conversion> {
    convert(env, from, to).map(|(_, conversion)| conversion)
}

/// As [`implicit`], with the cost that overload resolution gives it.
pub(crate) fn scored(env: Env<'_>, from: TypeId, to: TypeId) -> Option<(u32, Conversion)> {
    convert(env, from, to)
}

/// How `from` becomes `to` with no conversion of its value and no choice narrowed, so that no
/// value is lost.
pub(crate) fn cast(env: Env<'_>, from: TypeId, to: TypeId) -> bool {
    matches!(
        convert_value(env.undeclared(), from, to, false),
        Some((_, Conversion::None | Conversion::As))
    )
}

/// Whether `from` becomes `to` with no conversion of its value, though a choice may be narrowed.
pub(crate) fn casts(env: Env<'_>, from: TypeId, to: TypeId) -> bool {
    matches!(
        convert(env.undeclared(), from, to),
        Some((_, Conversion::None | Conversion::As))
    )
}

/// The cheapest implicit conversion from `arg` to `param`.
fn convert(env: Env<'_>, arg: TypeId, param: TypeId) -> Option<(u32, Conversion)> {
    convert_value(env, arg, param, true)
}

/// The cheapest implicit conversion from `arg` to `param`; without `choices`, none that takes
/// only some of a choice's alternatives, or that converts a value to one.
fn convert_value(
    env: Env<'_>,
    arg: TypeId,
    param: TypeId,
    choices: bool,
) -> Option<(u32, Conversion)> {
    env.prefer_undeclared(|env| convert_with(env, arg, param, choices))
}

/// As [`convert_value`], with whatever conversions `env` has.
fn convert_with(
    env: Env<'_>,
    arg: TypeId,
    param: TypeId,
    choices: bool,
) -> Option<(u32, Conversion)> {
    if arg == param {
        return Some((EXACT, Conversion::None));
    }
    if arg == TypeId::ANY {
        return Some((COMPATIBLE, Conversion::As));
    }
    if env.is_subtype(arg, param) {
        return Some((SUBTYPE, Conversion::None));
    }
    let types = env.types;
    let conversion_cost = || match types.kind(env.catalog, param) {
        Some(Kind::Class) => CLASS_CONVERSION,
        _ => SIMPLE_CONVERSION,
    };
    // Two System named types, the common case, convert only by an operator, or as declared.
    if arg.named_index().is_some() && param.named_index().is_some() {
        if let Some(conversion) = env.catalog.conversion(arg, param) {
            return Some((conversion_cost(), Conversion::Operator(conversion.operator)));
        }
        env.conversions?;
    }
    let base = |to| match types.kind(env.catalog, to) {
        Some(Kind::Simple) => SIMPLE_CONVERSION,
        _ => CLASS_CONVERSION,
    };
    if let Some(conversion) = env.function_conversion(arg, param) {
        let declared = match conversion {
            FunctionConversion::Model(_) => 0,
            FunctionConversion::Declared(_) => DECLARED_CONVERSION,
        };
        return Some((declared + conversion_cost(), Conversion::Function));
    }
    if let (Some(from), Some(to)) = (types.element(arg), types.element(param)) {
        let (cost, _) = convert_value(env, from, to, choices)?;
        return Some((base(to) + cost, Conversion::List));
    }
    if let (Some(from), Some(to)) = (types.point(arg), types.point(param)) {
        let (cost, _) = convert_value(env, from, to, choices)?;
        return Some((base(to) + cost, Conversion::Interval));
    }
    match (types.alternatives(arg), types.alternatives(param)) {
        (None, Some(to)) => {
            if to.iter().any(|&ty| env.is_subtype(arg, ty)) {
                return Some((COMPATIBLE, Conversion::As));
            }
            if !choices {
                return None;
            }
            if env.conversions.is_some() {
                return widen(env, arg, &to);
            }
            to.iter()
                .find_map(|&ty| Some((convert(env, arg, ty)?.0, ty)))
                .map(|(cost, ty)| (CAST + cost, Conversion::Widen(ty)))
        }
        (Some(from), to) if choices => {
            let narrows = match to {
                Some(to) => to
                    .iter()
                    .all(|&ty| from.iter().any(|&from| env.is_subtype(ty, from))),
                None => from.iter().any(|&from| env.is_subtype(from, param)),
            };
            if narrows {
                return Some((CAST, Conversion::As));
            }
            from.iter()
                .filter_map(|&from| convert(env, from, param))
                .map(|(cost, _)| cost)
                .min()
                .map(|cost| (CAST + cost, Conversion::Narrow))
        }
        _ => None,
    }
}

/// The conversion of `arg` to the alternative of a choice, `to`, that it converts to most cheaply,
/// then with the lowest type precedence, when only declared conversions do.
fn widen(env: Env<'_>, arg: TypeId, to: &[TypeId]) -> Option<(u32, Conversion)> {
    let mut best: Option<((u32, u32), TypeId)> = None;
    let mut tied = false;
    for &ty in to {
        let Some((cost, _)) = convert(env, arg, ty) else {
            continue;
        };
        let rank = (cost, env.types.precedence(env.catalog, ty));
        match best {
            Some((lowest, _)) if rank > lowest => {}
            Some((lowest, _)) if rank == lowest => tied = true,
            _ => {
                best = Some((rank, ty));
                tied = false;
            }
        }
    }
    let ((cost, _), ty) = best?;
    let conversion = if tied {
        Conversion::Tied
    } else {
        Conversion::Widen(ty)
    };
    Some((CAST + cost, conversion))
}

/// The alternatives of the choice `to` that `from` converts to equally well, when it is
/// [`Conversion::Tied`].
pub(crate) fn tied_alternatives(env: Env<'_>, from: TypeId, to: TypeId) -> Vec<TypeId> {
    let alternatives = env.types.alternatives(to);
    let ranked: Vec<_> = alternatives
        .iter()
        .flat_map(|to| to.iter())
        .filter_map(|&ty| {
            let (cost, _) = convert(env, from, ty)?;
            Some(((cost, env.types.precedence(env.catalog, ty)), ty))
        })
        .collect();
    let lowest = ranked.iter().map(|&(rank, _)| rank).min();
    let tied = ranked.into_iter().filter(|&(rank, _)| Some(rank) == lowest);
    tied.map(|(_, ty)| ty).collect()
}

/// The tuple type a tuple-constrained `T` binds to, as the translator instantiates it: the first
/// tuple, widened to each later one that is its supertype. Tuples that both subtype each other,
/// with their elements in another order, keep the first. `None` unless every type is a tuple
/// type that the bound reaches.
fn tuple_bound(env: Env<'_>, of: &[TypeId]) -> Option<TypeId> {
    let (&first, rest) = of.split_first()?;
    env.types.elements(first)?;
    rest.iter().try_fold(first, |bound, &ty| {
        if env.is_subtype(ty, bound) {
            Some(bound)
        } else if env.is_subtype(bound, ty) {
            Some(ty)
        } else {
            None
        }
    })
}

/// The one type every type in `of` reaches with the lowest total conversion cost, among those
/// types and their implicit conversion targets; `Any` when `of` is empty or all `Any`, which
/// never constrain it. A supertype absorbs its subtypes. `None` when nothing works or two
/// candidates tie. Only with `narrowing` may a choice lose alternatives on the way.
///
/// It binds a symmetric `T` from the concrete arguments in `T` positions, and gives list
/// selectors and conditionals their common type.
pub(crate) fn common_type(env: Env<'_>, of: &[TypeId], narrowing: bool) -> Option<TypeId> {
    let concrete: Vec<TypeId> = of.iter().copied().filter(|&ty| ty != TypeId::ANY).collect();
    let Some((&first, rest)) = concrete.split_first() else {
        return Some(TypeId::ANY);
    };
    if rest.iter().all(|&ty| ty == first) {
        return Some(first);
    }
    env.prefer_undeclared(|env| cheapest_type(env, &concrete, narrowing))
}

/// As [`common_type`], of types that differ, with whatever conversions `env` has.
fn cheapest_type(env: Env<'_>, concrete: &[TypeId], narrowing: bool) -> Option<TypeId> {
    let mut candidates: Vec<TypeId> = concrete
        .iter()
        .flat_map(|&arg| std::iter::once(arg).chain(env.conversion_targets(arg)))
        .collect();
    candidates.sort_unstable();
    candidates.dedup();
    let mut best: Option<(u32, TypeId)> = None;
    let mut tied = false;
    for candidate in candidates {
        let Some(cost) = concrete.iter().try_fold(0, |total, &arg| {
            convert_value(env, arg, candidate, narrowing).map(|(cost, _)| total + cost)
        }) else {
            continue;
        };
        match best {
            Some((lowest, _)) if cost > lowest => {}
            Some((lowest, _)) if cost == lowest => tied = true,
            _ => {
                best = Some((cost, candidate));
                tied = false;
            }
        }
    }
    best.filter(|_| !tied).map(|(_, ty)| ty)
}

/// The choice of the types in `of`, when they have no common type: `Any` never adds one, and a
/// supertype absorbs its subtypes.
pub(crate) fn choice_of(env: Env<'_>, of: &[TypeId]) -> Option<TypeId> {
    let all = of.iter().copied().filter(|&ty| ty != TypeId::ANY);
    let choice = env.types.choice(env.catalog, all)?;
    let Some(alternatives) = env.types.alternatives(choice) else {
        return Some(choice);
    };
    let absorbed = |ty: TypeId| {
        alternatives
            .iter()
            .any(|&sup| sup != ty && env.is_subtype(ty, sup) && !env.is_subtype(sup, ty))
    };
    let kept = alternatives.iter().copied().filter(|&ty| !absorbed(ty));
    env.types.choice(env.catalog, kept)
}

#[cfg(test)]
mod tests {
    use super::{Conversion, Outcome};
    use crate::LanguageVersion;
    use crate::catalog::{
        Catalog, Conversion as CatalogConversion, Generic, Kind, NamedType, Operator, OperatorName,
        Param, SYSTEM,
    };
    use crate::types::{TypeId, Types};

    const ANY: TypeId = TypeId::ANY;
    const BOOLEAN: TypeId = TypeId::BOOLEAN;
    const INTEGER: TypeId = TypeId::INTEGER;
    const DECIMAL: TypeId = TypeId::DECIMAL;
    const STRING: TypeId = TypeId::STRING;

    fn env<'a>(catalog: &'static Catalog, types: &'a Types) -> super::Env<'a> {
        super::Env {
            catalog,
            types,
            models: &[],
            conversions: None,
            version: LanguageVersion::V1_5,
        }
    }

    fn resolve(catalog: &'static Catalog, name: OperatorName, args: &[TypeId]) -> Outcome {
        super::resolve(env(catalog, &Types::default()), name, args)
    }

    fn resolved(
        catalog: &'static Catalog,
        name: OperatorName,
        args: &[TypeId],
    ) -> super::Resolution {
        match resolve(catalog, name, args) {
            Outcome::Resolved(resolution) => resolution,
            other => unreachable!("{other:?}"),
        }
    }

    #[test]
    fn overloads_newer_than_the_language_version_are_never_candidates() {
        let types = Types::default();
        let integers = types.list(INTEGER);
        let older = env(&SYSTEM, &types);
        let newer = super::Env {
            version: LanguageVersion::V2_0,
            ..older
        };
        let args = [integers, INTEGER];
        assert_eq!(
            super::resolve(older, OperatorName::Slice, &args),
            Outcome::NoMatch
        );
        assert_eq!(
            super::resolves_in_later_version(older, OperatorName::Slice, &args),
            Some(LanguageVersion::V2_0)
        );
        assert!(matches!(
            super::resolve(newer, OperatorName::Slice, &args),
            Outcome::Resolved(_)
        ));
        assert_eq!(
            super::resolves_in_later_version(newer, OperatorName::Slice, &args),
            None
        );
        // An argument that no version's overload takes is not gated.
        assert_eq!(
            super::resolves_in_later_version(older, OperatorName::Slice, &[STRING]),
            None
        );
    }

    #[test]
    fn quantity_overloads_respect_the_language_version_and_integer_promotion() {
        let types = Types::default();
        let older = env(&SYSTEM, &types);
        let newer = super::Env {
            version: LanguageVersion::V2_0,
            ..older
        };
        let args = [TypeId::QUANTITY, TypeId::QUANTITY];
        assert_eq!(
            super::resolve(older, OperatorName::Comparable, &args),
            Outcome::NoMatch
        );
        assert_eq!(
            super::resolves_in_later_version(older, OperatorName::Comparable, &args),
            Some(LanguageVersion::V2_0)
        );
        assert!(matches!(
            super::resolve(newer, OperatorName::Comparable, &args),
            Outcome::Resolved(_)
        ));
        assert_eq!(
            super::resolves_in_later_version(newer, OperatorName::Comparable, &args),
            None
        );
        // An argument that no version's overload takes is not gated.
        assert_eq!(
            super::resolves_in_later_version(older, OperatorName::Comparable, &[STRING, STRING]),
            None
        );
        // Integer still rounds as a Decimal once the Quantity overloads exist.
        let Outcome::Resolved(round) = super::resolve(newer, OperatorName::Round, &[INTEGER])
        else {
            unreachable!("Round(Integer) resolves")
        };
        assert_eq!(round.params, [DECIMAL]);
    }

    #[test]
    fn null_operands_are_cast_to_the_parameter() {
        let resolution = resolved(&SYSTEM, OperatorName::And, &[ANY, BOOLEAN]);
        assert_eq!(resolution.conversions, [Conversion::As, Conversion::None]);
        assert_eq!(resolution.params, [BOOLEAN, BOOLEAN]);
        assert_eq!(resolution.result, BOOLEAN);
    }

    #[test]
    fn an_unconvertible_argument_matches_nothing() {
        assert_eq!(
            resolve(&SYSTEM, OperatorName::Not, &[STRING]),
            Outcome::NoMatch
        );
        assert_eq!(
            resolve(&SYSTEM, OperatorName::And, &[BOOLEAN]),
            Outcome::NoMatch
        );
    }

    /// A catalog shaped like the translator's numeric corner: `Integer` converts to `Decimal`,
    /// `Pick` is overloaded on both, and `Coalesce` is generic.
    static NUMERIC: Catalog = Catalog {
        types: &[
            NamedType {
                name: "Any",
                kind: Kind::Simple,
                base: None,
            },
            NamedType {
                name: "Boolean",
                kind: Kind::Simple,
                base: Some(ANY),
            },
            NamedType {
                name: "Integer",
                kind: Kind::Simple,
                base: Some(ANY),
            },
            NamedType {
                name: "Decimal",
                kind: Kind::Simple,
                base: Some(ANY),
            },
            NamedType {
                name: "String",
                kind: Kind::Class,
                base: Some(ANY),
            },
        ],
        operators: &[
            // Stand-ins: the operator names only label the overload sets.
            Operator {
                name: OperatorName::And,
                generic: Generic::No,
                params: &[Param::Type(INTEGER), Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
                since: LanguageVersion::V1_5,
            },
            Operator {
                name: OperatorName::And,
                generic: Generic::No,
                params: &[Param::Type(DECIMAL), Param::Type(DECIMAL)],
                result: Param::Type(DECIMAL),
                since: LanguageVersion::V1_5,
            },
            Operator {
                name: OperatorName::And,
                generic: Generic::No,
                params: &[Param::Type(INTEGER), Param::Type(DECIMAL)],
                result: Param::Type(DECIMAL),
                since: LanguageVersion::V2_0,
            },
            Operator {
                name: OperatorName::Or,
                generic: Generic::Symmetric,
                params: &[Param::T, Param::T],
                result: Param::T,
                since: LanguageVersion::V1_5,
            },
            Operator {
                name: OperatorName::Xor,
                generic: Generic::No,
                params: &[Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
                since: LanguageVersion::V1_5,
            },
            Operator {
                name: OperatorName::Xor,
                generic: Generic::No,
                params: &[Param::Type(STRING)],
                result: Param::Type(STRING),
                since: LanguageVersion::V1_5,
            },
            Operator {
                name: OperatorName::Not,
                generic: Generic::No,
                params: &[Param::Type(BOOLEAN)],
                result: Param::Type(BOOLEAN),
                since: LanguageVersion::V1_5,
            },
            Operator {
                name: OperatorName::Not,
                generic: Generic::No,
                params: &[Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
                since: LanguageVersion::V1_5,
            },
        ],
        conversions: &[CatalogConversion {
            operator: OperatorName::Implies,
            implicit: true,
            from: INTEGER,
            to: DECIMAL,
        }],
    };

    #[test]
    fn the_cheapest_overload_wins() {
        let exact = resolved(&NUMERIC, OperatorName::And, &[INTEGER, INTEGER]);
        assert_eq!(exact.result, INTEGER);
        let mixed = resolved(&NUMERIC, OperatorName::And, &[INTEGER, DECIMAL]);
        assert_eq!(mixed.result, DECIMAL);
        assert_eq!(
            mixed.conversions,
            [
                Conversion::Operator(OperatorName::Implies),
                Conversion::None
            ]
        );
        // A better overload added to the same name competes only in its own version.
        let types = Types::default();
        let mut newer = env(&NUMERIC, &types);
        newer.version = LanguageVersion::V2_0;
        let Outcome::Resolved(exact) =
            super::resolve(newer, OperatorName::And, &[INTEGER, DECIMAL])
        else {
            unreachable!("2.0 has an exact match")
        };
        assert_eq!(exact.conversions, [Conversion::None, Conversion::None]);
    }

    #[test]
    fn type_precedence_breaks_a_score_tie() {
        // `null` is Compatible with both; Integer is a simple type and String a class type.
        assert_eq!(
            resolved(&NUMERIC, OperatorName::Xor, &[ANY]).result,
            INTEGER
        );
    }

    #[test]
    fn a_remaining_tie_is_ambiguous() {
        assert_eq!(
            resolve(&NUMERIC, OperatorName::Not, &[ANY]),
            Outcome::Ambiguous(vec![vec![BOOLEAN], vec![INTEGER]])
        );
    }

    #[test]
    fn generic_binding_is_symmetric() {
        for args in [[ANY, INTEGER], [INTEGER, ANY]] {
            let resolution = resolved(&NUMERIC, OperatorName::Or, &args);
            assert_eq!(resolution.result, INTEGER, "{args:?}");
            assert_eq!(resolution.params, [INTEGER, INTEGER]);
        }
        for args in [[INTEGER, DECIMAL], [DECIMAL, INTEGER]] {
            assert_eq!(resolved(&NUMERIC, OperatorName::Or, &args).result, DECIMAL);
        }
        assert_eq!(
            resolved(&NUMERIC, OperatorName::Or, &[ANY, ANY]).result,
            ANY
        );
        assert_eq!(
            resolve(&NUMERIC, OperatorName::Or, &[INTEGER, BOOLEAN]),
            Outcome::NoMatch
        );
    }

    #[test]
    fn coalesce_binds_t_from_its_first_operand() {
        // `Coalesce(null, 'a')`: the untyped first operand makes `T` Any.
        let resolution = resolved(&SYSTEM, OperatorName::Coalesce, &[ANY, STRING]);
        assert_eq!(resolution.params, [ANY, ANY]);
        assert_eq!(resolution.result, ANY);
        assert_eq!(resolution.conversions, [Conversion::None, Conversion::None]);
        // `Coalesce('a', null)`: `T` is String, and the null is cast to it.
        let resolution = resolved(&SYSTEM, OperatorName::Coalesce, &[STRING, ANY]);
        assert_eq!(resolution.result, STRING);
        assert_eq!(resolution.conversions, [Conversion::None, Conversion::As]);
        // Six operands match no overload.
        assert_eq!(
            resolve(&SYSTEM, OperatorName::Coalesce, &[ANY; 6]),
            Outcome::NoMatch
        );
    }

    #[test]
    fn lists_convert_element_by_element_and_never_promote_or_demote() {
        let types = Types::default();
        let integers = types.list(INTEGER);
        let decimals = types.list(DECIMAL);
        let anys = types.list(ANY);
        // A simple element type costs 4, plus the element's own conversion.
        assert_eq!(
            super::convert(env(&SYSTEM, &types), integers, decimals),
            Some((8, Conversion::List))
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), anys, types.list(STRING)),
            Some((6, Conversion::List))
        );
        // A list of a class type, or of lists, costs 5.
        assert_eq!(
            super::convert(env(&SYSTEM, &types), types.list(anys), types.list(integers)),
            Some((11, Conversion::List))
        );
        // Lists are covariant, so a list of a subtype needs nothing.
        assert_eq!(
            super::convert(env(&SYSTEM, &types), integers, anys),
            Some((1, Conversion::None))
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), INTEGER, integers),
            None
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), integers, INTEGER),
            None
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), decimals, integers),
            None
        );
    }

    #[test]
    fn intervals_convert_point_by_point_and_never_promote_or_demote() {
        let types = Types::default();
        let integers = types.interval(INTEGER);
        let decimals = types.interval(DECIMAL);
        assert_eq!(
            super::convert(env(&SYSTEM, &types), integers, decimals),
            Some((8, Conversion::Interval))
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), integers, types.interval(ANY)),
            Some((1, Conversion::None))
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), INTEGER, integers),
            None
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), integers, INTEGER),
            None
        );
        assert_eq!(
            super::convert(env(&SYSTEM, &types), integers, types.list(INTEGER)),
            None
        );
    }

    #[test]
    fn a_point_operand_picks_the_mixed_overload() {
        let types = Types::default();
        let integers = types.interval(INTEGER);
        let Outcome::Resolved(resolution) = super::resolve(
            env(&SYSTEM, &types),
            OperatorName::Before,
            &[integers, INTEGER],
        ) else {
            unreachable!("Before(Interval<Integer>, Integer) resolves")
        };
        assert_eq!(resolution.params, [integers, INTEGER]);
        let Outcome::Resolved(resolution) =
            super::resolve(env(&SYSTEM, &types), OperatorName::In, &[INTEGER, integers])
        else {
            unreachable!("In(Integer, Interval<Integer>) resolves")
        };
        assert_eq!(resolution.params, [INTEGER, integers]);
    }

    #[test]
    fn a_list_parameter_binds_t_to_the_element_type() {
        let types = Types::default();
        let strings = types.list(STRING);
        let Outcome::Resolved(resolution) =
            super::resolve(env(&SYSTEM, &types), OperatorName::Coalesce, &[strings])
        else {
            unreachable!("Coalesce(List<String>) resolves")
        };
        assert_eq!(resolution.params, [strings]);
        assert_eq!(resolution.result, STRING);
        // A list of lists as the first of three operands binds `T` to the list type.
        let Outcome::Resolved(resolution) = super::resolve(
            env(&SYSTEM, &types),
            OperatorName::Coalesce,
            &[strings, ANY, ANY],
        ) else {
            unreachable!("Coalesce(List<String>, Any, Any) resolves")
        };
        assert_eq!(resolution.result, strings);
        assert_eq!(resolution.conversions[1], Conversion::As);
    }
}
