//! Quantity `Round` and `Comparable` are CQL 2.0 System functions (ADR 0010).
//! Expectations follow the 2.0 publication.
//! - `Round(Quantity)` and `Round(Quantity, Integer)` return a Quantity with the operand's units
//!   (spec: 09-b-cqlreference#round, 04-logicalspecification#round).
//! - `Comparable(Quantity, Quantity)` is a Boolean `BinaryExpression`, null if either side is null
//!   (spec: 09-b-cqlreference#comparable, 04-logicalspecification#comparable).
//! - `X.round(Y)` is `Round(X, Y)` and `X.comparable(Y)` is `Comparable(X, Y)`
//!   (spec: 16-i-fhirpathtranslation#round, #comparable).
//!
//! The execution engine determines unit commensurability.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, EmptyResolver, LanguageVersion, LibraryRequest, ModelInfoRequest,
    Options, Resolver, Severity, Source, compile, to_json,
};
use serde_json::Value;

const VERSIONS: [LanguageVersion; 2] = [LanguageVersion::V1_5, LanguageVersion::V2_0];

const BOOLEAN: &str = "{urn:hl7-org:elm-types:r1}Boolean";
const DECIMAL: &str = "{urn:hl7-org:elm-types:r1}Decimal";
const INTEGER: &str = "{urn:hl7-org:elm-types:r1}Integer";
const QUANTITY: &str = "{urn:hl7-org:elm-types:r1}Quantity";

fn options(version: LanguageVersion) -> Options {
    let mut options = Options::default();
    options.language_version = version;
    options
}

fn compile_with(options: Options, text: &str) -> Compilation {
    compile(
        &Source::new("Test.cql", text),
        &EmptyResolver,
        &Cache::new(options),
    )
}

fn compile_in(version: LanguageVersion, text: &str) -> Compilation {
    compile_with(options(version), text)
}

/// The byte range of the `nth` occurrence (from 0) of `needle` in `text`.
fn at(text: &str, needle: &str, nth: usize) -> (u32, u32) {
    let start = text.match_indices(needle).nth(nth).unwrap().0;
    let start = u32::try_from(start).unwrap();
    (start, start + u32::try_from(needle.len()).unwrap())
}

fn found(compilation: &Compilation) -> Vec<(Code, u32, u32)> {
    compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.span.start, d.span.end))
        .collect()
}

/// One `code` Diagnostic spanning each whole call, in order.
fn at_calls(text: &str, calls: &[&str], code: Code) -> Vec<(Code, u32, u32)> {
    calls
        .iter()
        .map(|call| {
            let (start, end) = at(text, call, 0);
            (code, start, end)
        })
        .collect()
}

fn statements(compilation: &Compilation) -> Vec<Value> {
    let json: Value = serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    json["library"]["statements"]["def"]
        .as_array()
        .unwrap()
        .clone()
}

/// The ELM statements, from a compilation with no Diagnostics.
fn clean(compilation: &Compilation) -> Vec<Value> {
    assert!(
        compilation.diagnostics.is_empty(),
        "{:?}",
        compilation.diagnostics
    );
    statements(compilation)
}

/// The type names of a node's `signature`.
fn signature(node: &Value) -> Vec<&str> {
    node["signature"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ty| ty["name"].as_str().unwrap())
        .collect()
}

/// A Quantity literal's value and unit, as written.
fn quantity(node: &Value) -> (f64, &str) {
    assert_eq!(node["type"], "Quantity", "{node}");
    (
        node["value"].as_f64().unwrap(),
        node["unit"].as_str().unwrap(),
    )
}

/// A null argument cast to `ty`, as any null argument is.
fn null_as(node: &Value, ty: &str) {
    assert_eq!(node["type"], "As", "{node}");
    assert_eq!(node["asType"], ty, "{node}");
    assert_eq!(node["operand"]["type"], "Null", "{node}");
}

/// The `(operand, precision)` of a Quantity `Round`.
fn quantity_round(node: &Value) -> (&Value, Option<&Value>) {
    assert_eq!(node["type"], "Round", "{node}");
    assert_eq!(node["resultTypeName"], QUANTITY, "{node}");
    let precision = node.get("precision");
    let expected: &[&str] = if precision.is_some() {
        &[QUANTITY, INTEGER]
    } else {
        &[QUANTITY]
    };
    assert_eq!(signature(node), expected, "{node}");
    (&node["operand"], precision)
}

/// The `(left, right)` of a `Comparable`, in source order.
fn comparable(node: &Value) -> (&Value, &Value) {
    assert_eq!(node["type"], "Comparable", "{node}");
    assert_eq!(node["resultTypeName"], BOOLEAN, "{node}");
    assert_eq!(signature(node), [QUANTITY, QUANTITY], "{node}");
    let operands = node["operand"].as_array().unwrap();
    assert_eq!(operands.len(), 2, "{node}");
    (&operands[0], &operands[1])
}

/// Each call needs CQL 2.0 under 1.5: no ELM, a `version/required` error over the whole call
/// naming the function, and a note on how to select 2.0.
fn assert_gated(text: &str, calls: &[&str], name: &str) {
    let gated = compile_in(LanguageVersion::V1_5, text);
    assert!(gated.elm.is_none());
    assert_eq!(
        found(&gated),
        at_calls(text, calls, Code::LanguageVersionRequired)
    );
    for diagnostic in &gated.diagnostics {
        assert_eq!(diagnostic.code.as_str(), "version/required");
        assert_eq!(diagnostic.severity, Severity::Error);
        let message = diagnostic.message.to_lowercase();
        assert!(message.contains(&name.to_lowercase()), "{diagnostic:?}");
        assert!(message.contains("2.0"), "{diagnostic:?}");
        assert!(
            diagnostic
                .notes
                .iter()
                .any(|note| note.contains("--language-version 2.0")),
            "{diagnostic:?}"
        );
    }
}

#[test]
fn quantity_round_needs_two_point_zero_and_keeps_its_operand_and_precision() {
    let text = "library Test\ndefine A: Round(2.54 'cm')\ndefine B: Round(2.54 'cm', 1)\n\
                define C: (2.54 'cm').round()\ndefine D: (2.54 'cm').round(1)";
    let calls = [
        "Round(2.54 'cm')",
        "Round(2.54 'cm', 1)",
        "(2.54 'cm').round()",
        "(2.54 'cm').round(1)",
    ];
    assert_gated(text, &calls, "Round(Quantity");

    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    for (def, rounds_at) in defs.iter().zip([None, Some("1"), None, Some("1")]) {
        assert_eq!(def["resultTypeName"], QUANTITY, "{def}");
        // Rounding is left to the engine: the literal is not folded to `3 'cm'`.
        let (operand, precision) = quantity_round(&def["expression"]);
        assert_eq!(quantity(operand), (2.54, "cm"), "{def}");
        assert_eq!(precision.map(|p| p["value"].as_str().unwrap()), rounds_at);
        if let Some(precision) = precision {
            assert_eq!(precision["type"], "Literal", "{def}");
            assert_eq!(precision["resultTypeName"], INTEGER, "{def}");
        }
    }
}

#[test]
fn quantity_round_keeps_computed_and_null_operands() {
    let text = "library Test\ndefine Q: 5.5 'mg'\ndefine P: 2\n\
                define A: Round(Q, P)\ndefine B: Round(Q * 2, null)\n\
                define C: Round(null as Quantity)\ndefine D: Round(null as Quantity, 0)";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let (operand, precision) = quantity_round(&defs[2]["expression"]);
    assert_eq!(operand["type"], "ExpressionRef");
    assert_eq!(operand["name"], "Q");
    assert_eq!(precision.unwrap()["name"], "P");
    let (operand, precision) = quantity_round(&defs[3]["expression"]);
    assert_eq!(operand["type"], "Multiply");
    // A null precision is cast to Integer; the engine treats it as 0.
    null_as(precision.unwrap(), INTEGER);
    // A written cast is kept as written.
    for def in &defs[4..] {
        let (operand, _) = quantity_round(&def["expression"]);
        assert_eq!(operand["type"], "As", "{operand}");
        assert_eq!(operand["asTypeSpecifier"]["name"], QUANTITY, "{operand}");
        assert!(operand.get("locator").is_some(), "{operand}");
    }
}

#[test]
fn decimal_round_is_unchanged_by_the_quantity_overloads() {
    // An Integer or Long converts more cheaply to Decimal. For an untyped null or
    // a Decimal-or-Quantity choice, type precedence breaks the tie in favor of Decimal.
    let text = "library Test\ndefine A: Round(1)\ndefine B: Round(1, 2)\ndefine C: Round(1L)\n\
                define D: Round(3.14159, 3)\ndefine E: Round(null)\ndefine F: Round(null, 1)\n\
                define G: 1.round()\ndefine H: 1.5.round(null)\n\
                define function R(x Choice<Decimal, Quantity>): Round(x)";
    let older = clean(&compile_in(LanguageVersion::V1_5, text));
    let newer = clean(&compile_in(LanguageVersion::V2_0, text));
    assert_eq!(older, newer);
    for def in &newer {
        let round = &def["expression"];
        assert_eq!(round["type"], "Round", "{def}");
        assert_eq!(round["resultTypeName"], DECIMAL, "{def}");
        assert_eq!(signature(round)[0], DECIMAL, "{def}");
    }
    let operand = |i: usize| &newer[i]["expression"]["operand"];
    assert_eq!(operand(0)["type"], "ToDecimal");
    assert_eq!(operand(1)["type"], "ToDecimal");
    assert_eq!(operand(2)["type"], "ToDecimal");
    assert_eq!(operand(3)["type"], "Literal");
    null_as(operand(4), DECIMAL);
    null_as(operand(5), DECIMAL);
    assert_eq!(operand(6)["type"], "ToDecimal");
    null_as(&newer[7]["expression"]["precision"], INTEGER);
    assert_eq!(operand(8)["type"], "As");
    assert_eq!(operand(8)["asType"], DECIMAL);
    assert_eq!(operand(8)["operand"]["type"], "OperandRef");
}

#[test]
fn comparable_needs_two_point_zero_and_keeps_its_operand_order() {
    let text = "library Test\ndefine A: Comparable(1 'mg', 2 'g')\n\
                define B: (2 'g').comparable(1 'mg')\ndefine C: Comparable(null, null)";
    let calls = [
        "Comparable(1 'mg', 2 'g')",
        "(2 'g').comparable(1 'mg')",
        "Comparable(null, null)",
    ];
    assert_gated(text, &calls, "Comparable");

    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    for def in &defs {
        assert_eq!(def["resultTypeName"], BOOLEAN, "{def}");
    }
    let (left, right) = comparable(&defs[0]["expression"]);
    assert_eq!((quantity(left), quantity(right)), ((1.0, "mg"), (2.0, "g")));
    let (left, right) = comparable(&defs[1]["expression"]);
    assert_eq!((quantity(left), quantity(right)), ((2.0, "g"), (1.0, "mg")));
    let (left, right) = comparable(&defs[2]["expression"]);
    null_as(left, QUANTITY);
    null_as(right, QUANTITY);
}

#[test]
fn comparable_is_not_evaluated_for_incompatible_dimensions() {
    let text = "library Test\ndefine A: Comparable(1 'mg', 1 'm')\n\
                define B: (1 'd').comparable(1 'kg')\ndefine C: Comparable(1 'mg', null)";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let (left, right) = comparable(&defs[0]["expression"]);
    assert_eq!((quantity(left), quantity(right)), ((1.0, "mg"), (1.0, "m")));
    let (left, right) = comparable(&defs[1]["expression"]);
    assert_eq!((quantity(left), quantity(right)), ((1.0, "d"), (1.0, "kg")));
    let (left, right) = comparable(&defs[2]["expression"]);
    assert_eq!(quantity(left), (1.0, "mg"));
    null_as(right, QUANTITY);
}

#[test]
fn comparable_arguments_take_implicit_conversions() {
    let text = "library Test\ndefine A: Comparable(1 'mg', 2)\ndefine B: Comparable(1.5, 2 'mg')\n\
                define C: 1.comparable(2.0)";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let converted = |node: &Value, from: &str| {
        assert_eq!(node["type"], "ToQuantity", "{node}");
        assert_eq!(signature(node), [from], "{node}");
    };
    let (left, right) = comparable(&defs[0]["expression"]);
    assert_eq!(quantity(left), (1.0, "mg"));
    converted(right, INTEGER);
    let (left, right) = comparable(&defs[1]["expression"]);
    converted(left, DECIMAL);
    assert_eq!(quantity(right), (2.0, "mg"));
    let (left, right) = comparable(&defs[2]["expression"]);
    converted(left, INTEGER);
    converted(right, DECIMAL);
}

#[test]
fn invalid_quantity_calls_report_no_matching_overload_under_both_versions() {
    let text = "library Test\ndefine A: Comparable(1 'mg')\ndefine B: Comparable('a', 1 'mg')\n\
                define C: Comparable(1 'mg', 1 'g', 1 'm')\ndefine D: Comparable()\n\
                define E: (1 'mg').comparable()\ndefine F: 'a'.comparable(1 'mg')\n\
                define G: Round(1 'mg', 1.5)\ndefine H: Round(1 'mg', 1, 2)\n\
                define I: Round('a')\ndefine J: (1 'mg').round('a')";
    let calls = [
        "Comparable(1 'mg')",
        "Comparable('a', 1 'mg')",
        "Comparable(1 'mg', 1 'g', 1 'm')",
        "Comparable()",
        "(1 'mg').comparable()",
        "'a'.comparable(1 'mg')",
        "Round(1 'mg', 1.5)",
        "Round(1 'mg', 1, 2)",
        "Round('a')",
        "(1 'mg').round('a')",
    ];
    let expected = at_calls(text, &calls, Code::NoMatchingOverload);
    for version in VERSIONS {
        let compilation = compile_in(version, text);
        assert!(compilation.elm.is_none());
        assert_eq!(found(&compilation), expected, "{version:?}");
        for diagnostic in &compilation.diagnostics {
            // No hidden overload matches, so selecting 2.0 would not help.
            let notes = &diagnostic.notes;
            assert!(
                !notes.iter().any(|note| note.contains("--language-version")),
                "{diagnostic:?}"
            );
            assert_eq!(
                notes.iter().any(|note| note.contains("CQL 2.0")),
                version == LanguageVersion::V1_5,
                "{diagnostic:?}"
            );
        }
    }
}

#[test]
fn ambiguous_local_calls_never_fall_through_to_system() {
    // Each call would resolve in System under 2.0. Both local overloads accept null
    // with the same score and type precedence, in either declaration order (ADR 0008).
    for name in ["Round", "Comparable"] {
        for (first, second) in [("String", "Integer"), ("Integer", "String")] {
            let text = format!(
                "library Test\ndefine A: {name}(1 'm', null)\n\
                 define function {name}(q Quantity, x {first}): true\n\
                 define function {name}(q Quantity, x {second}): false"
            );
            let (start, end) = at(&text, name, 0);
            for version in VERSIONS {
                let compilation = compile_in(version, &text);
                assert!(compilation.elm.is_none());
                assert_eq!(found(&compilation), [(Code::AmbiguousCall, start, end)]);
            }
        }
    }
}

#[test]
fn local_functions_take_matching_calls_under_both_versions() {
    let text = "library Test\n\
                define function Comparable(a Quantity, b Quantity): true\n\
                define function Round(q Quantity, n Integer): q\n\
                define A: Comparable(1 'mg', 1 'g')\ndefine B: Round(1 'mg', 1)";
    for version in VERSIONS {
        let defs = clean(&compile_in(version, text));
        for (def, name) in defs[2..].iter().zip(["Comparable", "Round"]) {
            let call = &def["expression"];
            assert_eq!(call["type"], "FunctionRef", "{version:?} {call}");
            assert_eq!(call["name"], name, "{call}");
            assert_eq!(call["operand"].as_array().unwrap().len(), 2, "{call}");
        }
    }
}

#[test]
fn a_local_round_shadows_the_quantity_overload_only_where_it_exists() {
    let text = "library Test\n\
                define function Round(q Quantity, n Decimal): q\n\
                define A: Round(1 'mg', 1)";
    let (start, end) = at(text, "Round", 1);
    let older = compile_in(LanguageVersion::V1_5, text);
    assert!(older.diagnostics.is_empty(), "{:?}", older.diagnostics);
    let newer = compile_in(LanguageVersion::V2_0, text);
    assert_eq!(found(&newer), [(Code::ShadowsSystem, start, end)]);
    for compilation in [older, newer] {
        let call = &statements(&compilation)[1]["expression"];
        assert_eq!(call["type"], "FunctionRef", "{call}");
        assert_eq!(call["operand"][1]["type"], "ToDecimal", "{call}");
    }
}

#[test]
fn a_call_no_local_function_takes_falls_to_the_system_one() {
    let text = "library Test\n\
                define function Comparable(a String, b String): true\n\
                define function Round(s String): s\n\
                define A: Comparable(1 'mg', 1 'g')\ndefine B: Round(1 'mg')";
    let calls = ["Comparable(1 'mg', 1 'g')", "Round(1 'mg')"];
    let gated = compile_in(LanguageVersion::V1_5, text);
    assert_eq!(
        found(&gated),
        at_calls(text, &calls, Code::LanguageVersionRequired)
    );
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    comparable(&defs[2]["expression"]);
    quantity_round(&defs[3]["expression"]);
}

#[test]
fn the_comparable_method_takes_precedence_over_a_fluent_function_only_in_two_point_zero() {
    let text = "library Test\n\
                define fluent function comparable(a Quantity, b Quantity): false\n\
                define A: (1 'mg').comparable(1 'g')";
    let defs = clean(&compile_in(LanguageVersion::V1_5, text));
    let call = &defs[1]["expression"];
    assert_eq!(call["type"], "FunctionRef", "{call}");
    assert_eq!(call["name"], "comparable", "{call}");
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    comparable(&defs[1]["expression"]);
}

#[test]
fn comparable_with_an_implicit_receiver_follows_the_version() {
    let text = "library Test\ndefine A: { 1 'mg' }.where(comparable(1 'g'))";
    assert_gated(text, &["comparable(1 'g')"], "Comparable");
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let (left, right) = comparable(&defs[0]["expression"]["where"]);
    assert_eq!(left["type"], "AliasRef");
    assert_eq!(left["name"], "$this");
    assert_eq!(quantity(right), (1.0, "g"));
}

/// Included Libraries, by name.
#[derive(Debug)]
struct Libraries(&'static [(&'static str, &'static str)]);

impl Resolver for Libraries {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let (name, text) = self.0.iter().find(|(name, _)| *name == request.name)?;
        Some(Source::new(format!("{name}.cql"), *text))
    }
}

#[test]
fn an_included_library_follows_the_root_version() {
    const LIB: &str = "library Lib\ndefine R: Round(2.54 'cm')\n\
                       define C: Comparable(1 'mg', 1 'g')";
    let libraries = Libraries(&[("Lib", LIB)]);
    let text = "library Root\ninclude Lib called L\ndefine A: L.R\ndefine B: L.C";
    let compile_root = |version| {
        compile(
            &Source::new("Root.cql", text),
            &libraries,
            &Cache::new(options(version)),
        )
    };
    let compilation = compile_root(LanguageVersion::V1_5);
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.span.source.as_str(), d.code, d.span.start, d.span.end))
        .collect();
    let round = at(LIB, "Round(2.54 'cm')", 0);
    let compare = at(LIB, "Comparable(1 'mg', 1 'g')", 0);
    assert_eq!(
        found,
        [
            ("Lib.cql", Code::LanguageVersionRequired, round.0, round.1),
            (
                "Lib.cql",
                Code::LanguageVersionRequired,
                compare.0,
                compare.1
            ),
        ]
    );

    let defs = clean(&compile_root(LanguageVersion::V2_0));
    assert_eq!(defs[0]["resultTypeName"], QUANTITY);
    assert_eq!(defs[1]["resultTypeName"], BOOLEAN);
}

#[test]
fn optional_metadata_never_changes_the_operations() {
    let text = "library Test\ndefine A: Round(2.54 'cm', 1)\ndefine B: Comparable(1 'mg', 1 'g')";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let (round, compare) = (&defs[0]["expression"], &defs[1]["expression"]);
    for node in [round, compare] {
        assert!(node.get("localId").is_some(), "{node}");
        assert!(node.get("locator").is_some(), "{node}");
    }

    let mut bare = options(LanguageVersion::V2_0);
    bare.result_types = false;
    bare.locators = false;
    bare.local_ids = false;
    bare.signatures = false;
    bare.narrative = false;
    let defs = clean(&compile_with(bare, text));
    let (round, compare) = (&defs[0]["expression"], &defs[1]["expression"]);
    for node in [round, compare] {
        for key in ["localId", "locator", "resultTypeName"] {
            assert!(node.get(key).is_none(), "{key} {node}");
        }
        assert!(
            node.get("signature")
                .is_none_or(|s| s.as_array().unwrap().is_empty()),
            "{node}"
        );
    }
    assert_eq!(round["type"], "Round");
    assert_eq!(quantity(&round["operand"]), (2.54, "cm"));
    assert_eq!(round["precision"]["value"], "1");
    assert_eq!(compare["type"], "Comparable");
    let operands = compare["operand"].as_array().unwrap();
    assert_eq!(quantity(&operands[0]), (1.0, "mg"));
    assert_eq!(quantity(&operands[1]), (1.0, "g"));
}
