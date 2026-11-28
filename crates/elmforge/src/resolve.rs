//! Overload resolution (ADR 0008): a pure function of a catalog, an operator name, and the
//! argument types.
//!
//! Each candidate is scored by summing, over its operands, the cost of the cheapest implicit
//! conversion from the argument to the parameter: Exact 0, Subtype 1, Compatible 2 (an `Any`
//! argument, cast with `As`), simple conversion 4, class conversion 5. The lowest total wins; a
//! tie goes to the lower summed type precedence of the parameters, and a remaining tie is
//! ambiguous.
//!
//! A generic candidate binds `T` symmetrically: `Any` arguments never bind it while a concrete
//! argument exists, and `T` is the one type that every concrete argument reaches most cheaply.
//! Nothing is cached, so neither definition order nor operand order changes a resolution.

use crate::catalog::{Catalog, Kind, Operator, OperatorName, Param};
use crate::types::TypeId;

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
    /// An `Any` argument cast to the parameter type.
    As,
    /// An implicit conversion operator.
    Operator(OperatorName),
}

/// The chosen overload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Resolution {
    /// The parameter types, with `T` bound.
    pub(crate) params: Vec<TypeId>,
    pub(crate) result: TypeId,
    /// One per argument.
    pub(crate) conversions: Vec<Conversion>,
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
pub(crate) fn resolve(catalog: &'static Catalog, name: OperatorName, args: &[TypeId]) -> Outcome {
    let mut best: Vec<(u32, u32, Resolution)> = Vec::new();
    for operator in catalog.overloads(name) {
        let Some((score, resolution)) = candidate(catalog, operator, args) else {
            continue;
        };
        let precedence = resolution
            .params
            .iter()
            .map(|&param| catalog.precedence(param))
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
    operator: &'static Operator,
    args: &[TypeId],
) -> Option<(u32, Resolution)> {
    if operator.params.len() != args.len() {
        return None;
    }
    let bound = if operator.generic {
        let concrete: Vec<TypeId> = operator
            .params
            .iter()
            .zip(args)
            .filter(|&(&param, &arg)| param == Param::T && arg != TypeId::ANY)
            .map(|(_, &arg)| arg)
            .collect();
        Some(bind_type_parameter(catalog, &concrete)?)
    } else {
        None
    };
    let instantiate = |param: Param| match param {
        Param::Type(ty) => Some(ty),
        Param::T => bound,
    };
    let params = operator
        .params
        .iter()
        .map(|&param| instantiate(param))
        .collect::<Option<Vec<_>>>()?;
    let mut score = 0;
    let mut conversions = Vec::with_capacity(args.len());
    for (&arg, &param) in args.iter().zip(&params) {
        let (cost, conversion) = convert(catalog, arg, param)?;
        score += cost;
        conversions.push(conversion);
    }
    Some((
        score,
        Resolution {
            params,
            result: instantiate(operator.result)?,
            conversions,
        },
    ))
}

/// The cheapest implicit conversion from `arg` to `param`.
fn convert(catalog: &Catalog, arg: TypeId, param: TypeId) -> Option<(u32, Conversion)> {
    if arg == param {
        Some((EXACT, Conversion::None))
    } else if arg != TypeId::ANY && catalog.is_subtype(arg, param) {
        Some((SUBTYPE, Conversion::None))
    } else if arg == TypeId::ANY {
        Some((COMPATIBLE, Conversion::As))
    } else {
        let conversion = catalog.conversion(arg, param)?;
        let cost = match catalog.named(param).map(|named| named.kind) {
            Some(Kind::Class) => CLASS_CONVERSION,
            _ => SIMPLE_CONVERSION,
        };
        Some((cost, Conversion::Operator(conversion.operator)))
    }
}

/// `T` for the concrete (non-`Any`) arguments in `T` positions: `Any` when there are none,
/// otherwise the one candidate type that every argument reaches with the lowest total cost.
/// Candidates are the argument types and their implicit conversion targets.
fn bind_type_parameter(catalog: &Catalog, concrete: &[TypeId]) -> Option<TypeId> {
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
            convert(catalog, arg, candidate).map(|(cost, _)| total + cost)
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
    use super::{Conversion, Outcome, resolve};
    use crate::catalog::{
        Catalog, Conversion as CatalogConversion, Kind, NamedType, Operator, OperatorName, Param,
        SYSTEM,
    };
    use crate::types::TypeId;

    const ANY: TypeId = TypeId::ANY;
    const BOOLEAN: TypeId = TypeId::BOOLEAN;
    const INTEGER: TypeId = TypeId::INTEGER;
    const DECIMAL: TypeId = TypeId::DECIMAL;
    const STRING: TypeId = TypeId::STRING;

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
                generic: false,
                params: &[Param::Type(INTEGER), Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
            },
            Operator {
                name: OperatorName::And,
                generic: false,
                params: &[Param::Type(DECIMAL), Param::Type(DECIMAL)],
                result: Param::Type(DECIMAL),
            },
            Operator {
                name: OperatorName::Or,
                generic: true,
                params: &[Param::T, Param::T],
                result: Param::T,
            },
            Operator {
                name: OperatorName::Xor,
                generic: false,
                params: &[Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
            },
            Operator {
                name: OperatorName::Xor,
                generic: false,
                params: &[Param::Type(STRING)],
                result: Param::Type(STRING),
            },
            Operator {
                name: OperatorName::Not,
                generic: false,
                params: &[Param::Type(BOOLEAN)],
                result: Param::Type(BOOLEAN),
            },
            Operator {
                name: OperatorName::Not,
                generic: false,
                params: &[Param::Type(INTEGER)],
                result: Param::Type(INTEGER),
            },
        ],
        conversions: &[CatalogConversion {
            operator: OperatorName::Implies,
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
}
