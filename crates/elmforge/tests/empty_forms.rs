//! Empty braces under each Language Version (ADR 0010, "Empty braces").
//! - The 2.0 grammar makes the entries of `conceptDefinition`, `conceptSelector`, and
//!   `tupleTypeSpecifier` optional; the 1.5.3 grammar requires one (spec: 08-a-cqlsyntax;
//!   HL7/cql 1.5.3 `cql.g4`). Under 1.5 each empty form is one version-gate diagnostic on its
//!   braces.
//! - `tupleSelector`, `instanceSelector`, and `listSelector` are the same in both grammars, so
//!   `{:}` stays an empty tuple or instance (`Concept {:}` included), `{}` an empty list, and
//!   `Tuple {}` or `Code {}` in an expression is a syntax error in both.
//! - ELM `ConceptDef.code`, `Concept.code`, and `TupleTypeSpecifier.element` allow zero entries
//!   (spec: elm/schema/clinicalexpression.xsd, expression.xsd).
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, EmptyResolver, LanguageVersion, Options, Severity, Source, compile,
    to_json,
};
use serde_json::Value;

const VERSIONS: [LanguageVersion; 2] = [LanguageVersion::V1_5, LanguageVersion::V2_0];

const CONCEPT: &str = "{urn:hl7-org:elm-types:r1}Concept";
const INTEGER: &str = "{urn:hl7-org:elm-types:r1}Integer";

fn options(version: LanguageVersion) -> Options {
    let mut options = Options::default();
    options.language_version = version;
    options
}

/// Options with every optional metadata field off.
fn bare(version: LanguageVersion) -> Options {
    let mut options = options(version);
    options.result_types = false;
    options.locators = false;
    options.local_ids = false;
    options.signatures = false;
    options.narrative = false;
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

/// The ELM library, from a compilation with no Diagnostics.
fn clean(compilation: &Compilation) -> Value {
    assert!(
        compilation.diagnostics.is_empty(),
        "{:?}",
        compilation.diagnostics
    );
    let json: Value = serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    json["library"].clone()
}

/// The expression of the statement `name`.
fn expression<'a>(library: &'a Value, name: &str) -> &'a Value {
    let defs = library["statements"]["def"].as_array().unwrap();
    &defs.iter().find(|def| def["name"] == name).unwrap()["expression"]
}

fn no_entries(node: &Value, key: &str) {
    assert_eq!(node[key], serde_json::json!([]), "{node}");
}

/// Asserts `node` is a `TupleTypeSpecifier` with no elements.
fn empty_tuple_type(node: &Value) {
    assert_eq!(node["type"], "TupleTypeSpecifier", "{node}");
    no_entries(node, "element");
}

/// Asserts a 1.5 compilation reports one version-gate diagnostic at each range, and no ELM.
fn gated(text: &str, ranges: &[(u32, u32)]) {
    let compilation = compile_in(LanguageVersion::V1_5, text);
    assert!(compilation.elm.is_none());
    let expected: Vec<_> = ranges
        .iter()
        .map(|&(start, end)| (Code::LanguageVersionRequired, start, end))
        .collect();
    assert_eq!(found(&compilation), expected);
    for diagnostic in &compilation.diagnostics {
        assert_eq!(diagnostic.severity, Severity::Error);
        assert!(diagnostic.message.contains("2.0"), "{diagnostic:?}");
        assert!(
            diagnostic
                .notes
                .iter()
                .any(|note| note.contains("--language-version 2.0")),
            "{diagnostic:?}"
        );
    }
}

const TERMINOLOGY: &str = "library Test\ncodesystem CS: 'urn:cs'\ncode C: 'c' from CS\n";

#[test]
fn empty_forms_need_two_point_zero_on_their_braces() {
    let text = "library Test\nparameter P Tuple {}\nconcept K: { } display 'k'\n\
                define A: Concept {}\ndefine B: Concept {} display 'b'\n\
                define N: null as Tuple {}";
    gated(
        text,
        &[
            at(text, "{}", 0),
            at(text, "{ }", 0),
            at(text, "{}", 1),
            at(text, "{}", 2),
            at(text, "{}", 3),
        ],
    );
}

#[test]
fn an_empty_concept_declaration_has_no_codes_and_is_referenced_as_a_concept() {
    let text = format!("{TERMINOLOGY}concept K: {{}} display 'none'\nconcept J: {{}}\ndefine A: K");
    let library = clean(&compile_in(LanguageVersion::V2_0, &text));
    let defs = library["concepts"]["def"].as_array().unwrap();
    let (k, j) = (&defs[0], &defs[1]);
    assert_eq!((&k["name"], &k["display"]), (&"K".into(), &"none".into()));
    assert_eq!(k["resultTypeName"], CONCEPT, "{k}");
    no_entries(k, "code");
    assert_eq!(j["name"], "J");
    assert!(j.get("display").is_none(), "{j}");
    no_entries(j, "code");

    let a = expression(&library, "A");
    assert_eq!(
        (&a["type"], &a["name"]),
        (&"ConceptRef".into(), &"K".into())
    );
    assert_eq!(a["resultTypeName"], CONCEPT, "{a}");
}

#[test]
fn an_empty_concept_selector_is_a_concept_with_no_codes() {
    let text = format!(
        "{TERMINOLOGY}concept K: {{ C }}\ndefine A: Concept {{}}\n\
         define B: Concept {{ }} display 'none'\ndefine L: {{ K, Concept {{}} display 'd' }}\n\
         define E: K ~ Concept {{}}"
    );
    let library = clean(&compile_in(LanguageVersion::V2_0, &text));
    let a = expression(&library, "A");
    assert_eq!(a["type"], "Concept", "{a}");
    assert_eq!(a["resultTypeName"], CONCEPT, "{a}");
    assert!(a.get("display").is_none(), "{a}");
    no_entries(a, "code");
    let b = expression(&library, "B");
    assert_eq!(
        (&b["type"], &b["display"]),
        (&"Concept".into(), &"none".into())
    );
    no_entries(b, "code");

    let l = expression(&library, "L");
    assert_eq!(l["type"], "List", "{l}");
    assert_eq!(
        l["resultTypeSpecifier"]["elementType"]["name"], CONCEPT,
        "{l}"
    );
    let elements = l["element"].as_array().unwrap();
    assert_eq!(elements[0]["type"], "ConceptRef");
    assert_eq!(
        (&elements[1]["type"], &elements[1]["display"]),
        (&"Concept".into(), &"d".into())
    );

    let e = expression(&library, "E");
    assert_eq!(e["type"], "Equivalent", "{e}");
    assert_eq!(e["operand"][0]["type"], "ConceptRef", "{e}");
    assert_eq!(e["operand"][1]["type"], "Concept", "{e}");
    let signature = e["signature"].as_array().unwrap();
    assert_eq!(signature.len(), 2);
    for operand in signature {
        assert_eq!(operand["name"], CONCEPT, "{e}");
    }
}

#[test]
fn an_empty_concept_carries_metadata_only_when_asked() {
    let text = "library Test\nconcept K: {}\ndefine A: Concept {} display 'none'";
    let full = clean(&compile_in(LanguageVersion::V2_0, text));
    let a = expression(&full, "A");
    assert_eq!(a["locator"], "3:11-3:35");
    let chunk = &full["statements"]["def"][0]["annotation"][0]["s"]["value"][1];
    assert!(a["localId"].is_string());
    assert_eq!(chunk["r"], a["localId"]);
    assert_eq!(chunk["value"][0], "Concept {} display 'none'");
    let declaration = &full["concepts"]["def"][0];
    assert_eq!(declaration["locator"], "2:1-2:13");
    assert_eq!(
        declaration["annotation"][0]["s"]["value"][0],
        "concept K: {}"
    );

    let bare = clean(&compile_with(bare(LanguageVersion::V2_0), text));
    let a = expression(&bare, "A");
    assert_eq!(a["type"], "Concept");
    assert_eq!(a["display"], "none");
    no_entries(&bare["statements"]["def"][0], "annotation");
    for key in ["localId", "locator", "resultTypeName"] {
        assert!(a.get(key).is_none(), "{key}: {a}");
    }
    no_entries(a, "code");
    no_entries(&bare["concepts"]["def"][0], "code");
}

#[test]
fn an_empty_tuple_type_has_no_elements_and_takes_an_empty_tuple() {
    let text = "library Test\nparameter P Tuple {}\n\
                define function F(t Tuple {}): t\ndefine A: F({:})\n\
                define N: null as Tuple {}\ndefine L: List<Tuple {}> { Tuple {:} }";
    let library = clean(&compile_in(LanguageVersion::V2_0, text));
    let p = &library["parameters"]["def"][0];
    empty_tuple_type(&p["parameterTypeSpecifier"]);
    empty_tuple_type(&p["resultTypeSpecifier"]);

    let a = expression(&library, "A");
    assert_eq!(
        (&a["type"], &a["name"]),
        (&"FunctionRef".into(), &"F".into())
    );
    assert_eq!(a["operand"][0]["type"], "Tuple", "{a}");
    empty_tuple_type(&a["signature"][0]);
    empty_tuple_type(&a["resultTypeSpecifier"]);

    let n = expression(&library, "N");
    assert_eq!(n["type"], "As", "{n}");
    empty_tuple_type(&n["asTypeSpecifier"]);
    empty_tuple_type(&n["resultTypeSpecifier"]);

    let l = expression(&library, "L");
    assert_eq!(l["type"], "List", "{l}");
    empty_tuple_type(&l["resultTypeSpecifier"]["elementType"]);
}

#[test]
fn colon_braces_and_bare_braces_keep_their_meaning_in_both_versions() {
    let text = "library Test\nconcept K: { C }\ndefine T: Tuple {:}\ndefine U: {:}\n\
                define I: Concept {:}\ndefine L: {}\ndefine N: null as Tuple { a Integer }";
    let text = text.replace("library Test\n", TERMINOLOGY);
    for version in VERSIONS {
        let library = clean(&compile_in(version, &text));
        assert_eq!(library["concepts"]["def"][0]["code"][0]["name"], "C");
        for name in ["T", "U"] {
            let tuple = expression(&library, name);
            assert_eq!(tuple["type"], "Tuple", "{version:?} {tuple}");
            no_entries(tuple, "element");
            empty_tuple_type(&tuple["resultTypeSpecifier"]);
        }
        let i = expression(&library, "I");
        assert_eq!(i["type"], "Instance", "{version:?} {i}");
        assert_eq!(i["classType"], CONCEPT, "{i}");
        no_entries(i, "element");
        let l = expression(&library, "L");
        assert_eq!(l["type"], "List", "{version:?} {l}");
        no_entries(l, "element");
        let n = expression(&library, "N");
        let element = &n["asTypeSpecifier"]["element"][0];
        assert_eq!(element["name"], "a", "{n}");
        assert_eq!(element["elementType"]["name"], INTEGER, "{n}");
    }
}

#[test]
fn malformed_empty_forms_point_to_the_offending_token_in_both_versions() {
    // Each case's offending token is the first occurrence of its needle.
    let cases = [
        ("library Test\ndefine T: Tuple {}", "}"),
        ("library Test\nconcept K: {,}", ","),
        ("library Test\ndefine A: Concept {,}", ","),
        ("library Test\ndefine A: Concept {:} display 'x'", "display"),
        ("library Test\ndefine A: System.Concept {}", "}"),
        ("library Test\ndefine C: Code {}", "}"),
        ("library Test\ndefine Q: Quantity {}", "}"),
        ("library Test\nparameter P Tuple {:}", ":"),
    ];
    for version in VERSIONS {
        for (text, needle) in cases {
            let compilation = compile_in(version, text);
            assert!(compilation.elm.is_none(), "{version:?} {text}");
            let (start, end) = at(text, needle, 0);
            assert_eq!(
                found(&compilation),
                [(Code::UnexpectedToken, start, end)],
                "{version:?} {text}"
            );
        }
    }
}
