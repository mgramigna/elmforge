//! Overload resolution (ADR 0008): a pure function of a catalog, an operator name, and the
//! argument types.
//!
//! Each candidate is scored by summing, over its operands, the cost of the cheapest implicit
//! conversion from the argument to the parameter: Exact 0, Subtype 1, Compatible 2 (an `Any`
//! argument, or a value of one of a choice's alternatives, cast with `As`), simple conversion 4, class conversion 5. A list converts to another
//! list element by element, as the translator's list conversion does: 4 for a simple element
//! type, else 5, plus the element conversion's cost. An interval converts to another interval
//! point by point, scored the same way. List promotion and demotion, and interval promotion and
//! demotion, are never candidates. The lowest total wins; a tie goes to the lower summed type precedence of the
//! parameters, and a remaining tie is ambiguous.
//!
//! A generic candidate binds `T` symmetrically: `Any` arguments never bind it while a concrete
//! argument exists, and `T` is the one type that every concrete argument reaches most cheaply.
//! An overload the spec types by its first operand (`Coalesce`) binds `T` from that operand
//! alone. A tuple overload (`Equal`, `Equivalent`) binds it only to a tuple type, as the
//! translator does: to the first operand's, widened to a later operand's when that is a supertype. Nothing is cached, so definition order never changes a resolution.

use crate::catalog::{Catalog, Generic, Kind, Operator, OperatorName, Param};
use crate::types::{TypeId, Types};

const EXACT: u32 = 0;
const SUBTYPE: u32 = 1;
const COMPATIBLE: u32 = 2;
const SIMPLE_CONVERSION: u32 = 4;
const CLASS_CONVERSION: u32 = 5;

/// How an argument reaches its parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Conversion {
    /// The argument already has the parameter type, or a subtype of it.
    None,
    /// A cast to the parameter type: of an `Any` argument, or of a value to a choice that has its
    /// type among the alternatives.
    As,
    /// An implicit conversion operator.
    Operator(OperatorName),
    /// A list converted element by element; each element converts implicitly to the target's
    /// element type.
    List,
    /// An interval converted point by point; each bound converts implicitly to the target's
    /// point type.
    Interval,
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

/// Resolves a call to `name` with arguments of type `args`. No argument may be the error type.
pub(crate) fn resolve(
    catalog: &'static Catalog,
    types: &Types,
    name: OperatorName,
    args: &[TypeId],
) -> Outcome {
    let mut best: Vec<(u32, u32, Resolution)> = Vec::new();
    for operator in catalog.overloads(name) {
        let Some((score, resolution)) = candidate(catalog, types, operator, args) else {
            continue;
        };
        let precedence = resolution
            .params
            .iter()
            .map(|&param| types.precedence(catalog, param))
            .sum();
        match best.first() {
            Some(&(lowest, lowest_precedence, _))
                if (score, precedence) > (lowest, lowest_precedence) => {}
            Some(&(lowest, lowest_precedence, _))
                if (score, precedence) == (lowest, lowest_precedence) =>
            {
                best.push((score, precedence, resolution));
            }
            _ => best = vec![(score, precedence, resolution)],
        }
    }
    match best.len() {
        0 => Outcome::NoMatch,
        1 => best.pop().map_or(Outcome::NoMatch, |(_, _, resolution)| {
            Outcome::Resolved(resolution)
        }),
        _ => Outcome::Ambiguous(best.into_iter().map(|(_, _, r)| r.params).collect()),
    }
}

/// Scores `operator` against `args`, or `None` when some argument cannot reach its parameter.
fn candidate(
    catalog: &Catalog,
    types: &Types,
    operator: &'static Operator,
    args: &[TypeId],
) -> Option<(u32, Resolution)> {
    if operator.params.len() != args.len() {
        return None;
    }
    let bound = match operator.generic {
        Generic::No => None,
        Generic::Symmetric | Generic::Tuple => {
            let mut concrete = Vec::new();
            for (&param, &arg) in operator.params.iter().zip(args) {
                if let Binds::To(ty) = binds(types, param, arg)? {
                    concrete.push(ty);
                }
            }
            if operator.generic == Generic::Tuple {
                Some(tuple_bound(catalog, types, &concrete)?)
            } else {
                Some(common_type(catalog, types, &concrete)?)
            }
        }
        Generic::FirstOperand => {
            let (&param, &arg) = operator
                .params
                .iter()
                .zip(args)
                .find(|(param, _)| param.mentions_t())?;
            Some(match binds(types, param, arg)? {
                Binds::To(ty) => ty,
                Binds::Nothing => TypeId::ANY,
            })
        }
    };
    let params = operator
        .params
        .iter()
        .map(|&param| instantiate(types, param, bound))
        .collect::<Option<Vec<_>>>()?;
    let mut score = 0;
    let mut conversions = Vec::with_capacity(args.len());
    for (&arg, &param) in args.iter().zip(&params) {
        let (cost, conversion) = convert(catalog, types, arg, param)?;
        score += cost;
        conversions.push(conversion);
    }
    Some((
        score,
        Resolution {
            params,
            result: instantiate(types, operator.result, bound)?,
            conversions,
            score,
        },
    ))
}

/// What an argument says about `T`.
enum Binds {
    /// `T` must be this type.
    To(TypeId),
    /// Nothing: the parameter has no `T`, or the argument is `Any`, which converts to anything.
    Nothing,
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
    catalog: &Catalog,
    types: &Types,
    candidates: &[&[TypeId]],
    args: &[TypeId],
) -> Choice {
    let mut best: Vec<(u32, u32, Chosen)> = Vec::new();
    for (index, params) in candidates.iter().enumerate() {
        if params.len() != args.len() {
            continue;
        }
        let mut score = 0;
        let mut conversions = Vec::with_capacity(args.len());
        let mut matches = true;
        for (&arg, &param) in args.iter().zip(params.iter()) {
            let Some((cost, conversion)) = convert(catalog, types, arg, param) else {
                matches = false;
                break;
            };
            score += cost;
            conversions.push(conversion);
        }
        if !matches {
            continue;
        }
        let precedence = params.iter().map(|&p| types.precedence(catalog, p)).sum();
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
    match best.len() {
        0 => Choice::NoMatch,
        1 => best
            .pop()
            .map_or(Choice::NoMatch, |(_, _, chosen)| Choice::Resolved(chosen)),
        _ => Choice::Ambiguous(best.into_iter().map(|(_, _, c)| c.index).collect()),
    }
}

/// What `arg` binds `T` to through `param`, or `None` when its shape can never match.
fn binds(types: &Types, param: Param, arg: TypeId) -> Option<Binds> {
    match param {
        Param::Type(_) => Some(Binds::Nothing),
        Param::T | Param::List(_) | Param::Interval(_) if arg == TypeId::ANY => {
            Some(Binds::Nothing)
        }
        Param::T => Some(Binds::To(arg)),
        Param::List(inner) => binds(types, *inner, types.element(arg)?),
        Param::Interval(inner) => binds(types, *inner, types.point(arg)?),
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
pub(crate) fn implicit(
    catalog: &Catalog,
    types: &Types,
    from: TypeId,
    to: TypeId,
) -> Option<Conversion> {
    convert(catalog, types, from, to).map(|(_, conversion)| conversion)
}

/// The cheapest implicit conversion from `arg` to `param`.
fn convert(
    catalog: &Catalog,
    types: &Types,
    arg: TypeId,
    param: TypeId,
) -> Option<(u32, Conversion)> {
    if arg == param {
        Some((EXACT, Conversion::None))
    } else if arg == TypeId::ANY {
        Some((COMPATIBLE, Conversion::As))
    } else if types.is_subtype(catalog, arg, param) {
        Some((SUBTYPE, Conversion::None))
    } else if types.alternatives(arg).is_none()
        && let Some(alternatives) = types.alternatives(param)
        && alternatives
            .iter()
            .any(|&ty| types.is_subtype(catalog, arg, ty))
    {
        Some((COMPATIBLE, Conversion::As))
    } else if let (Some(from), Some(to)) = (types.element(arg), types.element(param)) {
        let (cost, _) = convert(catalog, types, from, to)?;
        let base = match types.kind(catalog, to) {
            Some(Kind::Simple) => SIMPLE_CONVERSION,
            _ => CLASS_CONVERSION,
        };
        Some((base + cost, Conversion::List))
    } else if let (Some(from), Some(to)) = (types.point(arg), types.point(param)) {
        let (cost, _) = convert(catalog, types, from, to)?;
        let base = match types.kind(catalog, to) {
            Some(Kind::Simple) => SIMPLE_CONVERSION,
            _ => CLASS_CONVERSION,
        };
        Some((base + cost, Conversion::Interval))
    } else {
        let conversion = catalog.conversion(arg, param)?;
        let cost = match types.kind(catalog, param) {
            Some(Kind::Class) => CLASS_CONVERSION,
            _ => SIMPLE_CONVERSION,
        };
        Some((cost, Conversion::Operator(conversion.operator)))
    }
}

/// The tuple type a tuple-constrained `T` binds to, as the translator instantiates it: the first
/// tuple, widened to each later one that is its supertype. Tuples that both subtype each other,
/// with their elements in another order, keep the first. `None` unless every type is a tuple
/// type that the bound reaches.
fn tuple_bound(catalog: &Catalog, types: &Types, of: &[TypeId]) -> Option<TypeId> {
    let (&first, rest) = of.split_first()?;
    types.elements(first)?;
    rest.iter().try_fold(first, |bound, &ty| {
        if types.is_subtype(catalog, ty, bound) {
            Some(bound)
        } else if types.is_subtype(catalog, bound, ty) {
            Some(ty)
        } else {
            None
        }
    })
}

/// The one type every type in `of` reaches with the lowest total conversion cost, among those
/// types and their implicit conversion targets; `Any` when `of` is empty or all `Any`, which
/// never constrain it. A supertype absorbs its subtypes. `None` when nothing works or two
/// candidates tie.
///
/// It binds a symmetric `T` from the concrete arguments in `T` positions, and gives list
/// selectors and conditionals their common type.
pub(crate) fn common_type(catalog: &Catalog, types: &Types, of: &[TypeId]) -> Option<TypeId> {
    let concrete: Vec<TypeId> = of.iter().copied().filter(|&ty| ty != TypeId::ANY).collect();
    if concrete.is_empty() {
        return Some(TypeId::ANY);
    }
    let mut candidates: Vec<TypeId> = concrete
        .iter()
        .flat_map(|&arg| std::iter::once(arg).chain(catalog.conversion_targets(arg)))
        .collect();
    candidates.sort_unstable();
    candidates.dedup();
    let mut best: Option<(u32, TypeId)> = None;
    let mut tied = false;
    for candidate in candidates {
        let Some(cost) = concrete.iter().try_fold(0, |total, &arg| {
            convert(catalog, types, arg, candidate).map(|(cost, _)| total + cost)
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

#[cfg(test)]
mod tests {
    use super::{Conversion, Outcome};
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

    fn resolve(catalog: &'static Catalog, name: OperatorName, args: &[TypeId]) -> Outcome {
        super::resolve(catalog, &Types::default(), name, args)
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
            },
            Operator {
                name: OperatorName::And,
                generic: Generic::No,
                params: &[Param::Type(DECIMAL), Param::Type(DECIMAL)],
                result: Param::Type(DECIMAL),
            },
            Operator {
                name: OperatorName::Or,
                generic: Generic::Symmetric,
                params: &[Param::T, Param::T],
                result: Param::T,
            },
            Operator {
                name: OperatorName::Xor,
                generic: Generic::No,
                params: &[Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
            },
            Operator {
                name: OperatorName::Xor,
                generic: Generic::No,
                params: &[Param::Type(STRING)],
                result: Param::Type(STRING),
            },
            Operator {
                name: OperatorName::Not,
                generic: Generic::No,
                params: &[Param::Type(BOOLEAN)],
                result: Param::Type(BOOLEAN),
            },
            Operator {
                name: OperatorName::Not,
                generic: Generic::No,
                params: &[Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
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
            super::convert(&SYSTEM, &types, integers, decimals),
            Some((8, Conversion::List))
        );
        assert_eq!(
            super::convert(&SYSTEM, &types, anys, types.list(STRING)),
            Some((6, Conversion::List))
        );
        // A list of a class type, or of lists, costs 5.
        assert_eq!(
            super::convert(&SYSTEM, &types, types.list(anys), types.list(integers)),
            Some((11, Conversion::List))
        );
        // Lists are covariant, so a list of a subtype needs nothing.
        assert_eq!(
            super::convert(&SYSTEM, &types, integers, anys),
            Some((1, Conversion::None))
        );
        assert_eq!(super::convert(&SYSTEM, &types, INTEGER, integers), None);
        assert_eq!(super::convert(&SYSTEM, &types, integers, INTEGER), None);
        assert_eq!(super::convert(&SYSTEM, &types, decimals, integers), None);
    }

    #[test]
    fn intervals_convert_point_by_point_and_never_promote_or_demote() {
        let types = Types::default();
        let integers = types.interval(INTEGER);
        let decimals = types.interval(DECIMAL);
        assert_eq!(
            super::convert(&SYSTEM, &types, integers, decimals),
            Some((8, Conversion::Interval))
        );
        assert_eq!(
            super::convert(&SYSTEM, &types, integers, types.interval(ANY)),
            Some((1, Conversion::None))
        );
        assert_eq!(super::convert(&SYSTEM, &types, INTEGER, integers), None);
        assert_eq!(super::convert(&SYSTEM, &types, integers, INTEGER), None);
        assert_eq!(
            super::convert(&SYSTEM, &types, integers, types.list(INTEGER)),
            None
        );
    }

    #[test]
    fn a_point_operand_picks_the_mixed_overload() {
        let types = Types::default();
        let integers = types.interval(INTEGER);
        let Outcome::Resolved(resolution) =
            super::resolve(&SYSTEM, &types, OperatorName::Before, &[integers, INTEGER])
        else {
            unreachable!("Before(Interval<Integer>, Integer) resolves")
        };
        assert_eq!(resolution.params, [integers, INTEGER]);
        let Outcome::Resolved(resolution) =
            super::resolve(&SYSTEM, &types, OperatorName::In, &[INTEGER, integers])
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
            super::resolve(&SYSTEM, &types, OperatorName::Coalesce, &[strings])
        else {
            unreachable!("Coalesce(List<String>) resolves")
        };
        assert_eq!(resolution.params, [strings]);
        assert_eq!(resolution.result, STRING);
        // A list of lists as the first of three operands binds `T` to the list type.
        let Outcome::Resolved(resolution) = super::resolve(
            &SYSTEM,
            &types,
            OperatorName::Coalesce,
            &[strings, ANY, ANY],
        ) else {
            unreachable!("Coalesce(List<String>, Any, Any) resolves")
        };
        assert_eq!(resolution.result, strings);
        assert_eq!(resolution.conversions[1], Conversion::As);
    }
}
