//! Terminology comparisons in Retrieves under CQL 2.0 (ADRs 0010 and 0012).
//!
//! - `~in`, `~contains`, and `contains` are code comparators
//!   (spec: 04-logicalspecification#codecomparator). `~in` resolves like `in`; `~contains` on a
//!   value set or code system path resolves like `ValueSetContains` or `CodeSystemContains`
//!   (09-b-cqlreference#equivalentcontains-valueset), and on a list like `EquivalentContains`.
//! - Without a comparator, a value set or code system code path compares a terminology that is
//!   not one by `~contains`, so a direct-reference code can select the extent of an activity not
//!   done (v2.0-changelog#contains-in-a-retrieve).
//!
//! Publication conflicts, decided here and in the README:
//!
//! - The 2.0 grammar note marks only `~in` and `~contains` as new, but its `codeComparator` rule
//!   also adds `contains`, which the 1.5.3 rule (`in`, `=`, `~`) lacks. All three need 2.0.
//! - The Author's Guide (02-authorsguide#filtering-with-terminology) still says a retrieve without
//!   a comparator uses `in` for a value set or code system and `~` otherwise, while the change
//!   summary's "Implicit equivalent contains" example relies on inferring `~contains`. Neither
//!   says what a value set path does with a list. Elmforge infers `~contains` for any terminology
//!   that is not a value set or code system, lists included, as `in` and `~` never resolve there.
//! - The pinned translator (5.7.0) has no 2.0 grammar. At 1.5 it infers `contains` for this case
//!   and then rejects it as unsupported, so no Oracle exists; these expectations are written from
//!   the specification.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Severity, Source, compile, to_json,
};
use serde_json::{Value, json};

const CODE: &str = "{urn:hl7-org:elm-types:r1}Code";

/// Serves one Model Info, `M`, with or without strict retrieve typing.
struct Model {
    strict: bool,
}

impl Resolver for Model {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        (request.name == "M").then(|| Source::new("M.xml", model_info(self.strict)))
    }

    fn library(&self, _request: &LibraryRequest<'_>) -> Option<Source> {
        None
    }
}

fn named(name: &str) -> String {
    format!(
        "<elementTypeSpecifier xsi:type=\"NamedTypeSpecifier\" namespace=\"System\" name=\"{name}\"/>"
    )
}

fn list_of(name: &str) -> String {
    format!(
        "<elementTypeSpecifier xsi:type=\"ListTypeSpecifier\">{}</elementTypeSpecifier>",
        named(name)
    )
}

/// `Obs` has a code of each kind; `NotDone` has the value set extent of an activity not done as
/// its primary code path; `Topic` has a choice of a Concept and a value set, as QI-Core 6.0.0's
/// `CommunicationNotDone.topic` does.
fn model_info(strict: bool) -> String {
    format!(
        "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"M\" version=\"1\" \
         url=\"urn:M\" strictRetrieveTyping=\"{strict}\">\
         <typeInfo xsi:type=\"ClassInfo\" name=\"Obs\" retrievable=\"true\" primaryCodePath=\"code\">\
         <element name=\"code\" elementType=\"System.Code\"/>\
         <element name=\"concepts\">{concepts}</element>\
         <element name=\"codes\">{codes}</element>\
         <element name=\"vs\" elementType=\"System.ValueSet\"/>\
         <element name=\"cs\" elementType=\"System.CodeSystem\"/>\
         <element name=\"n\" elementType=\"System.Integer\"/></typeInfo>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"NotDone\" retrievable=\"true\" primaryCodePath=\"extent\">\
         <element name=\"extent\" elementType=\"System.ValueSet\"/>\
         <element name=\"system\" elementType=\"System.CodeSystem\"/></typeInfo>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"Topic\" retrievable=\"true\" primaryCodePath=\"topic\">\
         <element name=\"topic\"><elementTypeSpecifier xsi:type=\"ChoiceTypeSpecifier\">\
         <choice xsi:type=\"NamedTypeSpecifier\" namespace=\"System\" name=\"Concept\"/>\
         <choice xsi:type=\"NamedTypeSpecifier\" namespace=\"System\" name=\"ValueSet\"/>\
         </elementTypeSpecifier></element></typeInfo>\
         </modelInfo>",
        concepts = list_of("Concept"),
        codes = list_of("Code"),
    )
}

/// Declarations shared by the tests. Terminology URLs are unreachable, so a lookup would fail.
const HEADER: &str = "\
library Test
using M
codesystem \"CS\": 'http://example.invalid/cs'
valueset \"VS\": 'http://example.invalid/vs'
code \"C\": '1' from \"CS\"
code \"D\": '2' from \"CS\"
concept \"Con\": { \"C\", \"D\" }
parameter \"PVS\" ValueSet
define \"VSE\": \"VS\"
define \"Codes\": { \"C\", \"D\" }
";

fn run(version: LanguageVersion, strict: bool, body: &str) -> (String, Compilation) {
    let text = format!("{HEADER}{body}");
    let mut options = Options::default();
    options.language_version = version;
    let compilation = compile(
        &Source::new("Test.cql", text.as_str()),
        &Model { strict },
        &Cache::new(options),
    );
    (text, compilation)
}

/// Each Diagnostic's code, severity, and the text it points at.
fn found(text: &str, compilation: &Compilation) -> Vec<(Code, Severity, String)> {
    compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.severity, text[d.span.range()].to_owned()))
        .collect()
}

/// The expression of the last definition in `body`, compiled under 2.0 with strict typing.
fn last(body: &str) -> Value {
    let (_, compilation) = run(LanguageVersion::V2_0, true, body);
    expression(&compilation)
}

fn expression(compilation: &Compilation) -> Value {
    assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
    assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
    let elm = compilation.elm.as_ref().unwrap();
    let json: Value = serde_json::from_str(&to_json(elm)).unwrap();
    let defs = json["library"]["statements"]["def"].as_array().unwrap();
    defs.last().unwrap()["expression"].clone()
}

/// The fields of a Retrieve that carry its meaning, with the shape of `codes`.
fn retrieve(node: &Value) -> Value {
    assert_eq!(node["type"], "Retrieve", "{node}");
    json!({
        "dataType": node["dataType"],
        "templateId": node["templateId"],
        "codeProperty": node["codeProperty"],
        "codeComparator": node["codeComparator"],
        "codes": shape(&node["codes"]),
    })
}

/// The structure of a terminology operand: node types, reference names, and list element
/// types, without metadata.
fn shape(node: &Value) -> Value {
    let kind = node["type"].as_str().unwrap_or_default();
    match kind {
        "CodeRef" | "ConceptRef" | "ValueSetRef" | "CodeSystemRef" | "ExpressionRef"
        | "ParameterRef" => json!([kind, node["name"]]),
        "ToList" => json!(["ToList", shape(&node["operand"])]),
        "Property" => json!(["Property", node["path"], shape(&node["source"])]),
        "List" => {
            let elements: Vec<Value> = node["element"]
                .as_array()
                .unwrap()
                .iter()
                .map(shape)
                .collect();
            json!([
                "List",
                node["resultTypeSpecifier"]["elementType"]["name"],
                elements
            ])
        }
        _ => json!([kind]),
    }
}

fn expected(class: &str, path: &str, comparator: &str, codes: Value) -> Value {
    let mut retrieve = json!({
        "dataType": format!("{{urn:M}}{class}"),
        "templateId": Value::Null,
        "codeProperty": path,
        "codeComparator": comparator,
    });
    retrieve["codes"] = codes;
    retrieve
}

fn to_list(of: Value) -> Value {
    Value::Array(vec!["ToList".into(), of])
}

fn code_ref(name: &str) -> Value {
    json!(["CodeRef", name])
}

fn codes_of_concept() -> Value {
    json!(["Property", "codes", ["ConceptRef", "Con"]])
}

#[test]
fn explicit_equivalent_in_keeps_the_path_and_the_terminology() {
    let list = json!(["List", CODE, [code_ref("C"), code_ref("D")]]);
    for (filter, path, codes) in [
        ("code ~in \"VS\"", "code", json!(["ValueSetRef", "VS"])),
        (
            "concepts ~in \"VS\"",
            "concepts",
            json!(["ValueSetRef", "VS"]),
        ),
        ("code ~in \"CS\"", "code", json!(["CodeSystemRef", "CS"])),
        (
            "concepts ~in \"CS\"",
            "concepts",
            json!(["CodeSystemRef", "CS"]),
        ),
        ("code ~in { \"C\", \"D\" }", "code", list),
        (
            "code ~in \"Codes\"",
            "code",
            json!(["ExpressionRef", "Codes"]),
        ),
    ] {
        let node = last(&format!("define A: [Obs: {filter}]"));
        assert_eq!(
            retrieve(&node),
            expected("Obs", path, "~in", codes),
            "{filter}"
        );
    }
}

#[test]
fn explicit_equivalent_contains_sends_the_codes_it_tests() {
    let list = json!(["List", CODE, [code_ref("C"), code_ref("D")]]);
    for (filter, path, codes) in [
        // A value set or code system contains a code, the codes of a Concept, or any of a list.
        ("vs ~contains \"C\"", "vs", to_list(code_ref("C"))),
        ("vs ~contains \"Con\"", "vs", codes_of_concept()),
        ("vs ~contains { \"C\", \"D\" }", "vs", list.clone()),
        ("cs ~contains \"C\"", "cs", to_list(code_ref("C"))),
        (
            "cs ~contains \"Codes\"",
            "cs",
            json!(["ExpressionRef", "Codes"]),
        ),
        // A list contains an equivalent code or Concept.
        ("codes ~contains \"C\"", "codes", to_list(code_ref("C"))),
        (
            "concepts ~contains \"C\"",
            "concepts",
            to_list(code_ref("C")),
        ),
        ("concepts ~contains \"Con\"", "concepts", codes_of_concept()),
    ] {
        let node = last(&format!("define A: [Obs: {filter}]"));
        assert_eq!(
            retrieve(&node),
            expected("Obs", path, "~contains", codes),
            "{filter}"
        );
    }
}

#[test]
fn explicit_contains_is_list_membership() {
    let node = last("define A: [Obs: codes contains \"C\"]");
    assert_eq!(
        retrieve(&node),
        expected("Obs", "codes", "contains", to_list(code_ref("C")))
    );
    // A Code converts to a Concept to compare, and is sent as the code it is.
    let node = last("define A: [Obs: concepts contains \"C\"]");
    assert_eq!(
        retrieve(&node),
        expected("Obs", "concepts", "contains", to_list(code_ref("C")))
    );
    // Plain `contains` has no terminology form (04-logicalspecification#codecomparator).
    let (text, compilation) = run(
        LanguageVersion::V2_0,
        true,
        "define A: [Obs: vs contains \"C\"]",
    );
    assert_eq!(
        found(&text, &compilation),
        [(Code::TerminologyMismatch, Severity::Error, "vs".to_owned())]
    );
}

#[test]
fn a_direct_reference_code_retrieves_from_a_value_set_path_by_equivalent_contains() {
    for (terminology, codes) in [
        ("\"C\"", to_list(code_ref("C"))),
        ("\"Con\"", codes_of_concept()),
        (
            "{ \"C\", \"D\" }",
            json!(["List", CODE, [code_ref("C"), code_ref("D")]]),
        ),
        ("\"Codes\"", json!(["ExpressionRef", "Codes"])),
    ] {
        let node = last(&format!("define A: [NotDone: {terminology}]"));
        assert_eq!(
            retrieve(&node),
            expected("NotDone", "extent", "~contains", codes),
            "{terminology}"
        );
    }
    // The same inference with a code path named.
    let node = last("define A: [NotDone: system ~contains \"C\"]");
    assert_eq!(
        retrieve(&node),
        expected("NotDone", "system", "~contains", to_list(code_ref("C")))
    );
}

#[test]
fn a_choice_with_a_value_set_alternative_unions_an_equivalent_contains() {
    // The spec's "Implicit equivalent contains" example, on QI-Core's `topic` shape: the Concept
    // alternative compares by `~`, the value set by `~contains`, in the choice's order.
    let node = last("define A: [Topic: \"C\"]");
    assert_eq!(node["type"], "Union", "{node}");
    let operands = node["operand"].as_array().unwrap();
    let alternatives: Vec<Value> = operands.iter().map(retrieve).collect();
    assert_eq!(
        alternatives,
        [
            expected("Topic", "topic", "~", to_list(code_ref("C"))),
            expected("Topic", "topic", "~contains", to_list(code_ref("C"))),
        ]
    );
    // Each alternative has its own copy of the code.
    let ids: Vec<&Value> = operands
        .iter()
        .map(|operand| &operand["codes"]["operand"]["localId"])
        .collect();
    assert_ne!(ids[0], ids[1]);
}

#[test]
fn dynamic_terminology_stays_an_expression() {
    for (filter, class, path, comparator, codes) in [
        (
            "code ~in \"VSE\"",
            "Obs",
            "code",
            "~in",
            json!(["ExpressionRef", "VSE"]),
        ),
        (
            "code ~in \"PVS\"",
            "Obs",
            "code",
            "~in",
            json!(["ParameterRef", "PVS"]),
        ),
        (
            "vs ~contains First(\"Codes\")",
            "Obs",
            "vs",
            "~contains",
            to_list(json!(["First"])),
        ),
        (
            "First(\"Codes\")",
            "NotDone",
            "extent",
            "~contains",
            to_list(json!(["First"])),
        ),
    ] {
        let node = last(&format!("define A: [{class}: {filter}]"));
        assert_eq!(
            retrieve(&node),
            expected(class, path, comparator, codes),
            "{filter}"
        );
    }
}

#[test]
fn a_missing_code_path_is_an_error() {
    for (body, at) in [
        ("define A: [Obs: nope ~in \"VS\"]", "nope"),
        ("define A: [Obs: nope ~contains \"C\"]", "nope"),
        ("define A: [Obs: code.nope ~in \"VS\"]", "nope"),
        ("define A: [Obs: nope contains \"C\"]", "nope"),
    ] {
        for strict in [true, false] {
            let (text, compilation) = run(LanguageVersion::V2_0, strict, body);
            assert!(compilation.elm.is_none(), "{body}");
            assert_eq!(
                found(&text, &compilation),
                [(Code::UnknownElement, Severity::Error, at.to_owned())],
                "{body}"
            );
        }
    }
}

#[test]
fn a_mismatched_comparison_follows_strict_retrieve_typing() {
    for (body, at, comparator, codes) in [
        (
            "define A: [Obs: n ~in \"VS\"]",
            "n",
            "~in",
            json!(["ValueSetRef", "VS"]),
        ),
        (
            "define A: [Obs: n ~contains \"C\"]",
            "n",
            "~contains",
            to_list(code_ref("C")),
        ),
        (
            "define A: [Obs: vs ~contains \"VS\"]",
            "vs",
            "~contains",
            json!(["ValueSetRef", "VS"]),
        ),
        (
            "define A: [NotDone: extent ~ \"C\"]",
            "extent",
            "~",
            to_list(code_ref("C")),
        ),
    ] {
        let (text, strict) = run(LanguageVersion::V2_0, true, body);
        assert!(strict.elm.is_none(), "{body}");
        assert_eq!(
            found(&text, &strict),
            [(Code::TerminologyMismatch, Severity::Error, at.to_owned())],
            "{body}"
        );
        // Without strict typing, a warning, and the translator's fallback: the terminology as it
        // is, a single value as a list of one.
        let (text, permissive) = run(LanguageVersion::V2_0, false, body);
        assert_eq!(
            found(&text, &permissive),
            [(Code::TerminologyMismatch, Severity::Warning, at.to_owned())],
            "{body}"
        );
        let node = expression(&permissive);
        assert_eq!(node["codeComparator"], comparator, "{body}");
        assert_eq!(shape(&node["codes"]), codes, "{body}");
    }
}

#[test]
fn a_value_set_compared_with_a_value_set_path_is_unsupported_under_both_versions() {
    for version in [LanguageVersion::V1_5, LanguageVersion::V2_0] {
        for (body, at) in [
            ("define A: [NotDone: \"VS\"]", "NotDone"),
            ("define A: [Topic: \"VS\"]", "Topic"),
        ] {
            let (text, compilation) = run(version, false, body);
            assert_eq!(
                found(&text, &compilation),
                [(Code::Unsupported, Severity::Error, at.to_owned())],
                "{body} under {version}"
            );
        }
    }
}

#[test]
fn the_new_comparisons_need_two_point_zero() {
    for (body, at) in [
        ("define A: [Obs: code ~in \"VS\"]", "~in"),
        ("define A: [Obs: code ~in { \"C\" }]", "~in"),
        // `~contains` before a name the 1.5 grammar could read as a query source.
        ("define A: [Obs: vs ~contains \"C\"]", "~contains"),
        (
            "define A: [Obs: vs ~contains First(\"Codes\")]",
            "~contains",
        ),
        // Or before what it cannot.
        ("define A: [Obs: vs ~contains { \"C\" }]", "~contains"),
        ("define A: [Obs: vs ~contains 'x']", "~contains"),
        // 1.5 reads the path as a terminology `codes contains "C"`.
        (
            "define A: [Obs: codes contains \"C\"]",
            "codes contains \"C\"",
        ),
        (
            "define A: [Obs: concepts.codes contains \"C\"]",
            "concepts.codes contains \"C\"",
        ),
        // The inferred comparison points at the direct-reference code.
        ("define A: [NotDone: \"C\"]", "\"C\""),
        ("define A: [NotDone: { \"C\" }]", "{ \"C\" }"),
        ("define A: [Topic: \"Con\"]", "\"Con\""),
    ] {
        for strict in [true, false] {
            let (text, compilation) = run(LanguageVersion::V1_5, strict, body);
            assert!(compilation.elm.is_none(), "{body}");
            assert_eq!(
                found(&text, &compilation),
                [(
                    Code::LanguageVersionRequired,
                    Severity::Error,
                    at.to_owned()
                )],
                "{body}"
            );
            let (_, compilation) = run(LanguageVersion::V2_0, strict, body);
            assert!(
                compilation.elm.is_some(),
                "{body}: {:?}",
                compilation.diagnostics
            );
        }
    }
}

#[test]
fn one_point_five_keeps_its_readings_where_they_resolve() {
    // `~` and a terminology named `contains`.
    let body = "define \"contains\": \"C\"\ndefine A: [Obs: code ~contains]";
    let (_, compilation) = run(LanguageVersion::V1_5, true, body);
    assert_eq!(
        retrieve(&expression(&compilation)),
        expected(
            "Obs",
            "code",
            "~",
            to_list(json!(["ExpressionRef", "contains"]))
        )
    );
    // `~` and a query whose source is `contains`, which 1.5 compares as it can.
    let body = "define \"contains\": { \"C\" }\ndefine A: [Obs: code ~contains X]";
    let (text, compilation) = run(LanguageVersion::V1_5, false, body);
    assert_eq!(
        found(&text, &compilation),
        [(
            Code::TerminologyMismatch,
            Severity::Warning,
            "code".to_owned()
        )]
    );
    let node = expression(&compilation);
    assert_eq!(node["codeComparator"], "~");
    assert_eq!(node["codes"]["type"], "Query");
    // A terminology `<name> contains <x>` whose name is defined.
    let body = "define \"codes\": { \"C\" }\ndefine A: [Obs: codes contains \"C\"]";
    let (text, compilation) = run(LanguageVersion::V1_5, false, body);
    assert!(
        found(&text, &compilation)
            .iter()
            .all(|(code, ..)| *code != Code::LanguageVersionRequired),
        "{:?}",
        compilation.diagnostics
    );
}

#[test]
fn existing_retrieves_compile_the_same_under_both_versions() {
    for body in [
        "define A: [Obs]",
        "define A: [Obs: \"VS\"]",
        "define A: [Obs: \"C\"]",
        "define A: [Obs: \"Con\"]",
        "define A: [Obs: \"Codes\"]",
        "define A: [Obs: code in \"VS\"]",
        "define A: [Obs: concepts in \"CS\"]",
        "define A: [Obs: code ~ \"C\"]",
        "define A: [Obs: code = \"C\"]",
        "define A: [Obs: code in { \"C\" }]",
        "define A: [Obs: code in \"PVS\"]",
    ] {
        let elm = |version| {
            let (_, compilation) = run(version, true, body);
            assert!(
                compilation.diagnostics.is_empty(),
                "{body}: {:?}",
                compilation.diagnostics
            );
            to_json(compilation.elm.as_ref().unwrap())
        };
        assert_eq!(
            elm(LanguageVersion::V1_5),
            elm(LanguageVersion::V2_0),
            "{body}"
        );
    }
}

/// The text of a narrative chunk, and the `localId`s its chunks point at.
fn narrative(chunk: &Value, text: &mut String, ids: &mut Vec<String>) {
    if let Some(id) = chunk["r"].as_str() {
        ids.push(id.to_owned());
    }
    for key in ["value", "s"] {
        for part in chunk[key].as_array().into_iter().flatten() {
            match part.as_str() {
                Some(written) => text.push_str(written),
                None => narrative(part, text, ids),
            }
        }
    }
}

#[test]
fn source_narrative_covers_the_new_comparators() {
    let definitions = [
        "define A: [Obs: vs ~contains \"C\"]",
        "define B: [Obs: code ~in \"VS\"]",
        "define E: [NotDone: \"C\"]",
    ];
    let (_, compilation) = run(LanguageVersion::V2_0, true, &definitions.join("\n"));
    assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
    let json: Value = serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    let defs = json["library"]["statements"]["def"].as_array().unwrap();
    for (def, written) in defs[defs.len() - definitions.len()..]
        .iter()
        .zip(definitions)
    {
        let (mut text, mut ids) = (String::new(), Vec::new());
        narrative(&def["annotation"][0]["s"], &mut text, &mut ids);
        assert_eq!(text, written);
        let retrieve = def["expression"]["localId"].as_str().unwrap();
        assert!(ids.iter().any(|id| id == retrieve), "{written}: {ids:?}");
    }
}
