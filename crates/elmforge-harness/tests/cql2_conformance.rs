//! CQL 2.0 expectations for the pinned suite (ADRs 0006 and 0010). The pinned translator
//! has no 2.0 mode. Compare new expressions with hand-written ELM, and shared expressions
//! with their 1.5 Oracles. Runtime results are reported by `tools/e2e/run.ts --cql-2`.
#![cfg(test)]

use std::collections::BTreeSet;
use std::sync::OnceLock;

use elmforge::{Cache, Code, LanguageVersion, Options};
use elmforge_harness::corpus::{Case, compile_case, discover, run_case};
use elmforge_harness::deviations::Registry;
use elmforge_harness::json::{self, Json};
use elmforge_harness::normalize::{compare, normalize_statement, statements_mut};
use elmforge_harness::{narrative, workspace_root};

const LIST_TESTS: &str = "CqlListOperatorsTest";
const ARITHMETIC_TESTS: &str = "CqlArithmeticFunctionsTest";
const STRING_TESTS: &str = "CqlStringOperatorsTest";

#[derive(Clone, Copy)]
enum Source {
    Integers,
    Empty,
    Null,
}
use Source::{Empty, Integers, Null};

/// Each Slice case: the last column of its call, its source, and its indexes as written (`""`
/// when omitted).
const SLICE: [(&str, u32, Source, [&str; 2]); 10] = [
    ("SliceAll", 26, Integers, ["", ""]),
    ("SliceEmpty", 12, Empty, ["", ""]),
    ("SliceEnd", 32, Integers, ["1", "3"]),
    ("SliceEndNull", 35, Integers, ["1", "null"]),
    ("SliceNegative", 30, Integers, ["-2", ""]),
    ("SliceNull", 13, Null, ["", ""]),
    ("SlicePast", 29, Integers, ["5", ""]),
    ("SliceStart", 29, Integers, ["1", ""]),
    ("SliceStartAndNegative", 33, Integers, ["1", "-1"]),
    ("SliceStartNull", 32, Integers, ["null", ""]),
];

// Build the expected JSON independently of lowering, with all semantic fields present.
fn node<const N: usize>(kind: &str, fields: [(&str, Json); N]) -> Json {
    let mut object = vec![
        ("type".to_owned(), Json::String(kind.to_owned())),
        ("annotation".to_owned(), Json::Array(vec![])),
    ];
    object.extend(fields.map(|(key, value)| (key.to_owned(), value)));
    Json::Object(object)
}

fn system(name: &str) -> Json {
    Json::String(format!("{{urn:hl7-org:elm-types:r1}}{name}"))
}

fn named(name: &str) -> Json {
    node("NamedTypeSpecifier", [("name", system(name))])
}

fn literal(ty: &str, value: &str) -> Json {
    node(
        "Literal",
        [
            ("resultTypeName", system(ty)),
            ("valueType", system(ty)),
            ("value", Json::String(value.to_owned())),
        ],
    )
}

fn null() -> Json {
    node("Null", [("resultTypeName", system("Any"))])
}

fn null_as(ty: &str) -> Json {
    node(
        "As",
        [
            ("resultTypeName", system(ty)),
            ("asType", system(ty)),
            ("signature", Json::Array(vec![])),
            ("operand", null()),
        ],
    )
}

// spec: 09-b-cqlreference#slice, 04-logicalspecification#slice
fn slice_source(source: Source, list: &Json) -> Json {
    let elements = match source {
        Integers => Vec::from(["1", "2", "3", "4", "5"].map(|n| literal("Integer", n))),
        Empty => vec![],
        Null => {
            return node(
                "As",
                [
                    ("asTypeSpecifier", list.clone()),
                    ("resultTypeSpecifier", list.clone()),
                    ("signature", Json::Array(vec![])),
                    ("operand", null()),
                ],
            );
        }
    };
    node(
        "List",
        [
            ("element", Json::Array(elements)),
            ("resultTypeSpecifier", list.clone()),
        ],
    )
}

fn slice_index(cql: &str) -> Json {
    let result = ("resultTypeName", system("Integer"));
    match cql {
        "" => node("Null", [result]),
        "null" => null_as("Integer"),
        _ => match cql.strip_prefix('-') {
            Some(digits) => node(
                "Negate",
                [
                    result,
                    ("signature", Json::Array(vec![named("Integer")])),
                    ("operand", literal("Integer", digits)),
                ],
            ),
            None => literal("Integer", cql),
        },
    }
}

/// Test, last column of the call, input and pattern.
const MATCHES_FULL: [(&str, u32, &str, Option<&str>); 3] = [
    ("MatchesFullFalse", 41, "N8000123123", Some("N[0-9]{8}")),
    ("MatchesFullNull", 26, "ABC", None),
    ("MatchesFullTrue", 42, "N8000123123", Some("N[0-9]{10}")),
];

fn concatenate(left: Json, right: Json) -> Json {
    node(
        "Concatenate",
        [
            ("resultTypeName", system("String")),
            ("signature", Json::Array(vec![])),
            ("operand", Json::Array(vec![left, right])),
        ],
    )
}

/// Each precision case, the digits of its operand, and the unit if it is a Quantity. Its
/// predecessor case drops the `Precision` suffix.
const PRECISION: [(&str, &str, &str); 5] = [
    ("PredecessorOf101DPrecision", "1.01", ""),
    ("PredecessorOf1DPrecision", "1.0", ""),
    ("PredecessorOf1QCMPrecision", "1.0", "cm"),
    ("SuccessorOf101DPrecision", "1.01", ""),
    ("SuccessorOf1DPrecision", "1.0", ""),
];

/// The one case whose `versionTo` is below 1.5.3, so that neither version runs it.
const NEITHER: &str = "CqlDateTimeOperatorsTest/DateTimeComponentFromTimezoneOffset";

/// An operand of an equivalent membership case, as written.
#[derive(Clone, Copy)]
enum Operand {
    /// A String literal.
    Text(&'static str),
    /// `null as String`.
    NullText,
    /// An untyped `null`, which takes the list's element type.
    Untyped,
    /// A list selector, `None` for an untyped `null` element.
    List(&'static [Option<&'static str>]),
    /// `null as List<String>`.
    NullTexts,
}
use Operand::{List, NullText, NullTexts, Text, Untyped};

const ABC: &[Option<&str>] = &[Some("A"), Some("B"), Some("C")];
const BC: &[Option<&str>] = &[Some("B"), Some("C")];

/// Each equivalent membership case: its operands in source order, and the element type `T` of
/// `~in(T, List<T>)` and `~contains(List<T>, T)`.
const EQUIVALENT_IN: [(&str, Operand, Operand, &str); 4] = [
    ("EquivalentInIsFalse", Text("a"), List(BC), "String"),
    ("EquivalentInIsTrue", Text("a"), List(ABC), "String"),
    (
        "EquivalentInNullRightIsFalse",
        Text("a"),
        NullTexts,
        "String",
    ),
    (
        "NullEquivalentInIsTrue",
        Untyped,
        List(&[Some("1"), Some("3"), Some("5"), None]),
        "Integer",
    ),
];
const EQUIVALENT_CONTAINS: [(&str, Operand, Operand, &str); 5] = [
    ("EquivalentContainsIsFalse", List(BC), Text("a"), "String"),
    ("EquivalentContainsIsTrue", List(ABC), Text("a"), "String"),
    (
        "EquivalentContainsNullIsFalse",
        List(ABC),
        NullText,
        "String",
    ),
    (
        "EquivalentContainsNullIsTrue",
        List(&[Some("A"), Some("B"), Some("C"), None]),
        NullText,
        "String",
    ),
    (
        "EquivalentContainsNullLeftIsFalse",
        NullTexts,
        Text("a"),
        "String",
    ),
];

/// One discovery pass over the pinned suite: each case, and whether it applies to 1.5 and to 2.0
/// by both of its version bounds.
fn suite() -> &'static [(Case, bool, bool)] {
    static SUITE: OnceLock<Vec<(Case, bool, bool)>> = OnceLock::new();
    SUITE.get_or_init(|| {
        let cases = discover(&workspace_root().join("tests/corpus/conformance")).unwrap();
        let bounds = |case: Case| {
            let conformance = case.file.conformance.as_ref().unwrap();
            let one_five = conformance.applies_to(LanguageVersion::V1_5).unwrap();
            let two = conformance.applies_to(LanguageVersion::V2_0).unwrap();
            (case, one_five, two)
        };
        cases.into_iter().map(bounds).collect()
    })
}

fn find(file: &str, test: &str, version: LanguageVersion) -> &'static Case {
    let name = format!("{file}/{test}");
    let found = suite().iter().find_map(|(case, one_five, two)| {
        let applies = match version {
            LanguageVersion::V1_5 => *one_five,
            LanguageVersion::V2_0 => *two,
        };
        (applies && case.name == name).then_some(case)
    });
    assert!(found.is_some(), "no case {name} for CQL {version}");
    found.unwrap()
}

fn cache(language_version: LanguageVersion) -> Cache {
    let mut options = Options::default();
    options.language_version = language_version;
    Cache::new(options)
}

/// Compiles a case and returns its one definition, after checking its narrative (ADR 0004).
fn compile(case: &Case, cache: &Cache) -> Json {
    let (text, compilation) = compile_case(case, cache).unwrap();
    assert!(
        !compilation.has_errors(),
        "{}: {:?}",
        case.name,
        compilation.diagnostics
    );
    let library = compilation.elm.as_ref().unwrap();
    let mut document = json::parse(&elmforge::to_json(library)).unwrap();
    assert_eq!(narrative::check(&text, &document), [], "{}", case.name);
    let defs = statements_mut(&mut document).unwrap();
    assert_eq!(defs.len(), 1, "{}", case.name);
    defs.pop().unwrap()
}

fn locator(value: &Json) -> Option<&str> {
    value.get("locator").and_then(Json::as_str)
}

fn check_locators(def: &Json, end: u32, test: &str) {
    let expression = def.get("expression").unwrap();
    assert_eq!(
        locator(def),
        Some(format!("3:1-4:{end}").as_str()),
        "{test}"
    );
    assert_eq!(
        locator(expression),
        Some(format!("4:3-4:{end}").as_str()),
        "{test}"
    );
}

#[test]
fn the_suite_version_bounds_select_the_tagged_cases() {
    let names = |file: &str, tests: &[&str]| -> BTreeSet<String> {
        tests.iter().map(|test| format!("{file}/{test}")).collect()
    };
    let only = |bounds: (bool, bool)| -> BTreeSet<String> {
        let matching = suite().iter().filter(|(_, a, b)| (*a, *b) == bounds);
        matching.map(|(case, ..)| case.name.clone()).collect()
    };
    let precision = PRECISION.map(|(test, ..)| test);
    let mut tagged = names(LIST_TESTS, &SLICE.map(|row| row.0));
    tagged.extend(names(ARITHMETIC_TESTS, &precision));
    tagged.extend(names(STRING_TESTS, &MATCHES_FULL.map(|row| row.0)));
    tagged.extend(names(LIST_TESTS, &EQUIVALENT_IN.map(|row| row.0)));
    tagged.extend(names(LIST_TESTS, &EQUIVALENT_CONTAINS.map(|row| row.0)));
    assert_eq!(only((false, true)), tagged, "lower bound 2.0");
    let predecessors = precision.map(|test| test.trim_end_matches("Precision"));
    let predecessors = names(ARITHMETIC_TESTS, &predecessors);
    assert_eq!(only((true, false)), predecessors, "upper bound 1.5.3");
    let neither = BTreeSet::from([NEITHER.to_owned()]);
    assert_eq!(only((false, false)), neither, "upper bound 1.3");
    assert_eq!(only((true, true)).len(), 2010, "shared suite cases");
}

#[test]
fn slice_cases_compile_to_the_expected_elm_at_two() {
    let two = cache(LanguageVersion::V2_0);
    for (test, end, source, indexes) in SLICE {
        let case = find(LIST_TESTS, test, LanguageVersion::V2_0);
        let def = compile(case, &two);
        let expression = def.get("expression").unwrap();
        check_locators(&def, end, test);

        let element = match source {
            Integers => "Integer",
            Empty | Null => "Any",
        };
        let list = node("ListTypeSpecifier", [("elementType", named(element))]);
        let mut signature = vec![list.clone()];
        for (key, bound) in ["startIndex", "endIndex"].into_iter().zip(indexes) {
            if bound.is_empty() {
                assert_eq!(locator(expression.get(key).unwrap()), None, "{test}.{key}");
            } else {
                signature.push(named("Integer"));
            }
        }
        let [start, stop] = indexes.map(slice_index);
        let expected = node(
            "Slice",
            [
                ("resultTypeSpecifier", list.clone()),
                ("signature", Json::Array(signature)),
                ("source", slice_source(source, &list)),
                ("startIndex", start),
                ("endIndex", stop),
            ],
        );
        let actual = normalize_statement(def);
        assert_eq!(
            compare(&list, actual.get("resultTypeSpecifier").unwrap()),
            Ok(()),
            "{test}"
        );
        assert_eq!(
            compare(&expected, actual.get("expression").unwrap()),
            Ok(()),
            "{test}"
        );
    }
}

// spec: 09-b-cqlreference#matchesfull, 16-i-fhirpathtranslation#matchesfull
// Group the pattern so both anchors apply to every alternative. String + propagates null.
#[test]
fn matches_full_cases_compile_to_anchored_matches_at_two() {
    let two = cache(LanguageVersion::V2_0);
    let string = |value| literal("String", value);
    for (test, end, input, pattern) in MATCHES_FULL {
        let def = compile(find(STRING_TESTS, test, LanguageVersion::V2_0), &two);
        check_locators(&def, end, test);
        assert_eq!(
            def.get("resultTypeName"),
            Some(&system("Boolean")),
            "{test}"
        );

        let pattern = pattern.map_or_else(|| null_as("String"), string);
        let anchored = concatenate(concatenate(string("^(?:"), pattern), string(")$"));
        let expected = node(
            "Matches",
            [
                ("resultTypeName", system("Boolean")),
                (
                    "signature",
                    Json::Array(vec![named("String"), named("String")]),
                ),
                ("operand", Json::Array(vec![string(input), anchored])),
            ],
        );
        let actual = normalize_statement(def);
        assert_eq!(
            compare(&expected, actual.get("expression").unwrap()),
            Ok(()),
            "{test}"
        );
    }
}

// spec: 09-b-cqlreference#predecessor, 09-b-cqlreference#successor
#[test]
fn precision_cases_keep_their_digits_at_two() {
    let registry = Registry::load(&workspace_root().join("tests/deviations.toml")).unwrap();
    let (one_five, two) = (cache(LanguageVersion::V1_5), cache(LanguageVersion::V2_0));
    for (test, digits, unit) in PRECISION {
        let case = find(ARITHMETIC_TESTS, test, LanguageVersion::V2_0);
        assert_eq!(run_case(case, &two, &registry), Ok(()), "{test}");
        let actual = normalize_statement(compile(case, &two));
        let expression = actual.get("expression").unwrap();
        let operator = test.split_once("Of").unwrap().0;
        assert_eq!(
            expression.get("type").and_then(Json::as_str),
            Some(operator),
            "{test}"
        );
        let operand = expression.get("operand").unwrap();
        let (kind, value) = if unit.is_empty() {
            assert_eq!(operand.get("valueType"), Some(&system("Decimal")), "{test}");
            ("Decimal", Json::String(digits.to_owned()))
        } else {
            assert_eq!(
                operand.get("unit"),
                Some(&Json::String(unit.to_owned())),
                "{test}"
            );
            ("Quantity", Json::Number(digits.to_owned()))
        };
        assert_eq!(operand.get("value"), Some(&value), "{test}");
        assert_eq!(
            expression.get("resultTypeName"),
            Some(&system(kind)),
            "{test}"
        );
        assert_eq!(
            compare(
                &Json::Array(vec![named(kind)]),
                expression.get("signature").unwrap()
            ),
            Ok(()),
            "{test}"
        );
        let earlier = find(
            ARITHMETIC_TESTS,
            test.trim_end_matches("Precision"),
            LanguageVersion::V1_5,
        );
        let previous = normalize_statement(compile(earlier, &one_five));
        assert_eq!(previous.get("expression"), Some(expression), "{test}");
    }
}

fn list_of(element: &str) -> Json {
    node("ListTypeSpecifier", [("elementType", named(element))])
}

/// `null as <type>`, written in the source, so not strict (04-logicalspecification#as).
fn explicit_null(result: (&str, Json), ty: Json) -> Json {
    node(
        "As",
        [
            result,
            ("asTypeSpecifier", ty),
            ("strict", Json::Bool(false)),
            ("signature", Json::Array(vec![])),
            ("operand", null()),
        ],
    )
}

/// An operand of `~in` or `~contains` after the usual generic list membership conversions:
/// untyped nulls take the element type `T`, as they do for `in` and `contains`.
fn membership_operand(operand: Operand, element: &str) -> Json {
    let list = list_of(element);
    match operand {
        Text(value) => literal(element, value),
        NullText => explicit_null(("resultTypeName", system(element)), named(element)),
        Untyped => null_as(element),
        NullTexts => explicit_null(("resultTypeSpecifier", list.clone()), list),
        List(items) => {
            let values = items
                .iter()
                .map(|item| item.map_or_else(|| null_as(element), |value| literal(element, value)))
                .collect();
            node(
                "List",
                [
                    ("element", Json::Array(values)),
                    ("resultTypeSpecifier", list),
                ],
            )
        }
    }
}

/// The source span of an operand, or of the source expression an implicit conversion wraps.
fn source_locator(operand: &Json) -> Option<&str> {
    locator(operand).or_else(|| operand.get("operand").and_then(locator))
}

// spec: 09-b-cqlreference#equivalentin, 09-b-cqlreference#equivalentcontains,
// 04-logicalspecification#equivalentin, 04-logicalspecification#equivalentcontains
// Both are BinaryExpressions over operands in source order; `A ~in B` is the converse of
// `B ~contains A`, so the signatures mirror each other.
#[test]
fn equivalent_membership_cases_compile_to_binary_expressions_at_two() {
    let (one_five, two) = (cache(LanguageVersion::V1_5), cache(LanguageVersion::V2_0));
    let cases = EQUIVALENT_IN
        .map(|row| ("EquivalentIn", " ~in ", row))
        .into_iter()
        .chain(EQUIVALENT_CONTAINS.map(|row| ("EquivalentContains", " ~contains ", row)));
    for (kind, operator, (test, left, right, element)) in cases {
        let case = find(LIST_TESTS, test, LanguageVersion::V2_0);

        // The forms are new in 2.0, so 1.5 rejects them and returns no ELM (ADR 0007).
        let (text, earlier) = compile_case(case, &one_five).unwrap();
        assert!(earlier.elm.is_none(), "{test} at 1.5");
        assert_eq!(earlier.diagnostics.len(), 1, "{test}");
        let diagnostic = &earlier.diagnostics[0];
        assert_eq!(diagnostic.code, Code::LanguageVersionRequired, "{test}");
        assert_eq!(&text[diagnostic.span.range()], operator.trim(), "{test}");

        let line = text.lines().nth(3).unwrap();
        let split = line.find(operator).unwrap();
        let (left_end, right_start) = (split, split + operator.len() + 1);
        let end = u32::try_from(line.len()).unwrap();
        let def = compile(case, &two);
        check_locators(&def, end, test);
        assert_eq!(
            def.get("resultTypeName"),
            Some(&system("Boolean")),
            "{test}"
        );
        let operands = match def.get("expression").unwrap().get("operand") {
            Some(Json::Array(operands)) => operands.as_slice(),
            _ => &[],
        };
        let spans: Vec<Option<&str>> = operands.iter().map(source_locator).collect();
        let left_span = format!("4:3-4:{left_end}");
        let right_span = format!("4:{right_start}-4:{end}");
        assert_eq!(
            spans,
            [Some(left_span.as_str()), Some(right_span.as_str())],
            "{test}"
        );

        let (item, list) = (named(element), list_of(element));
        let signature = match kind {
            "EquivalentIn" => vec![item, list],
            _ => vec![list, item],
        };
        let expected = node(
            kind,
            [
                ("resultTypeName", system("Boolean")),
                ("signature", Json::Array(signature)),
                (
                    "operand",
                    Json::Array(vec![
                        membership_operand(left, element),
                        membership_operand(right, element),
                    ]),
                ),
            ],
        );
        let actual = normalize_statement(def);
        assert_eq!(
            compare(&expected, actual.get("expression").unwrap()),
            Ok(()),
            "{test}"
        );
    }
}

/// The bounds are the compiler's too: at 1.5 each tagged case that uses something new is one version
/// Diagnostic and no ELM (ADR 0007), and the precision cases, which do not, compile.
#[test]
fn one_five_rejects_the_tagged_cases_that_need_two() {
    let one_five = cache(LanguageVersion::V1_5);
    let mut rejected = 0;
    for (case, ..) in suite().iter().filter(|(_, one, two)| !one && *two) {
        let (_, compilation) = compile_case(case, &one_five).unwrap();
        let codes: Vec<Code> = compilation.diagnostics.iter().map(|d| d.code).collect();
        if PRECISION
            .iter()
            .any(|(test, ..)| case.name == format!("{ARITHMETIC_TESTS}/{test}"))
        {
            assert_eq!(codes, [], "{}", case.name);
            continue;
        }
        assert_eq!(codes, [Code::LanguageVersionRequired], "{}", case.name);
        assert!(compilation.elm.is_none(), "{}", case.name);
        rejected += 1;
    }
    assert_eq!(rejected, 22);
}

/// A 1.5 Library keeps its meaning under 2.0 (ADR 0010): each case that applies to both versions
/// has the same Diagnostics and ELM.
#[test]
fn shared_cases_compile_the_same_under_both_versions() {
    let (one_five, two) = (cache(LanguageVersion::V1_5), cache(LanguageVersion::V2_0));
    let mut differ = Vec::new();
    for (case, ..) in suite().iter().filter(|(_, one, two)| *one && *two) {
        let [old, new] = [&one_five, &two].map(|cache| compile_case(case, cache).unwrap().1);
        if old != new {
            differ.push(case.name.as_str());
        }
    }
    assert_eq!(differ, [""; 0]);
}

/// The new functions reuse ELM nodes already emitted in 1.5.
#[test]
fn existing_slice_and_matches_expressions_compile_the_same_under_both_versions() {
    let (one_five, two) = (cache(LanguageVersion::V1_5), cache(LanguageVersion::V2_0));
    let selected: Vec<&Case> = suite()
        .iter()
        .filter(|(case, one_five, two)| {
            let bounds = case.file.conformance.as_ref().unwrap();
            *one_five
                && *two
                && matches!(
                    (bounds.file.as_str(), bounds.group.as_str()),
                    (LIST_TESTS, "Skip" | "Take" | "Tail") | (STRING_TESTS, "Matches")
                )
        })
        .map(|(case, ..)| case)
        .collect();
    assert_eq!(
        selected.len(),
        7 + 8 + 5 + 8,
        "Skip, Take, Tail and Matches cases"
    );
    for case in selected {
        let elm = |cache| {
            let (_, compilation) = compile_case(case, cache).unwrap();
            assert!(
                !compilation.has_errors(),
                "{}: {:?}",
                case.name,
                compilation.diagnostics
            );
            elmforge::to_json(compilation.elm.as_ref().unwrap())
        };
        assert_eq!(elm(&one_five), elm(&two), "{}", case.name);
    }
}

/// Every `Retrieve` in `value`, in document order, iteratively, since ELM nests deeply.
fn retrieves(value: &Json) -> Vec<&Json> {
    let mut found = Vec::new();
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        match value {
            Json::Object(fields) => {
                if value.get("type").and_then(Json::as_str) == Some("Retrieve") {
                    found.push(value);
                }
                pending.extend(fields.iter().rev().map(|(_, field)| field));
            }
            Json::Array(items) => pending.extend(items.iter().rev()),
            _ => {}
        }
    }
    found
}

/// Selecting 2.0 adds retrieve comparators and infers `~contains` only for a value set or code
/// system code path, which the FHIR 4.0.1 Measure Corpus never has. Its Retrieves, and the rest
/// of its ELM, are the same under both versions.
#[test]
fn measure_corpus_retrieves_compile_the_same_under_both_versions() {
    let (one_five, two) = (cache(LanguageVersion::V1_5), cache(LanguageVersion::V2_0));
    let cases = discover(&workspace_root().join("tests/corpus/measures")).unwrap();
    let mut total = 0;
    for case in &cases {
        let elm = |cache| {
            let (_, compilation) = compile_case(case, cache).unwrap();
            assert!(
                !compilation.has_errors(),
                "{}: {:?}",
                case.name,
                compilation.diagnostics
            );
            elmforge::to_json(compilation.elm.as_ref().unwrap())
        };
        let (old, new) = (elm(&one_five), elm(&two));
        let (old_json, new_json) = (json::parse(&old).unwrap(), json::parse(&new).unwrap());
        let found = retrieves(&old_json);
        assert_eq!(found, retrieves(&new_json), "{}", case.name);
        total += found.len();
        assert_eq!(old, new, "{}", case.name);
    }
    assert!(
        cases.len() >= 20,
        "{} Measure Corpus Libraries",
        cases.len()
    );
    assert!(total >= 100, "{total} Measure Corpus Retrieves");
}
