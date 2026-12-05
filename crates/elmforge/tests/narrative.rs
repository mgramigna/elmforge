//! Source narrative (`Annotation.s`, ADR 0004) through the public compile seam.

use elmforge::{
    Cache, Compilation, LibraryRequest, ModelInfoRequest, Options, Resolver, Source, compile,
    to_json,
};
use serde_json::{Value, json};

/// Supplies one included Library, `Lib` version `2`, and one Model Info, `M`, with a context
/// `T`.
struct LibResolver;

const MODEL: &str = "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
    xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"M\" version=\"1\" url=\"urn:M\">\
    <typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"System.Any\"/>\
    <contextInfo name=\"T\" keyElement=\"id\"><contextType namespace=\"M\" name=\"T\"/></contextInfo>\
    </modelInfo>";

impl Resolver for LibResolver {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        (request.name == "M").then(|| Source::new("M.xml", MODEL))
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        (request.name == "Lib").then(|| Source::new("Lib.cql", "library Lib version '2'"))
    }
}

const HEADERS: &str = "\
/* @author: Me */
library Foo version '1'

// the system model
using System

include Lib version '2' called L /* trailing */
// the definition
define X: 1
";

#[cfg(test)]
fn compile_with(options: Options, text: &str) -> Compilation {
    compile(
        &Source::new("Foo.cql", text),
        &LibResolver,
        &Cache::new(options),
    )
}

#[cfg(test)]
fn library(options: Options, text: &str) -> Value {
    let compilation = compile_with(options, text);
    assert!(
        compilation.diagnostics.is_empty(),
        "{:?}",
        compilation.diagnostics
    );
    let mut document: Value =
        serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    document["library"].take()
}

#[test]
fn header_using_and_include_carry_narrative_from_their_header_comments() {
    let library = library(Options::default(), HEADERS);
    assert_eq!(
        library["annotation"],
        json!([{
            "type": "Annotation",
            "t": [{"name": "author", "value": "Me"}],
            "s": {"value": ["/* @author: Me */\nlibrary Foo version '1'"]},
        }])
    );
    assert_eq!(
        library["usings"]["def"][0]["annotation"],
        json!([{
            "type": "Annotation",
            "t": [],
            "s": {"value": ["// the system model\n", {"r": "1", "value": ["using System"]}]},
        }])
    );
    assert_eq!(
        library["includes"]["def"][0]["annotation"],
        json!([{
            "type": "Annotation",
            "t": [],
            "s": {"r": "2", "value": ["include Lib version '2' called L"]},
        }])
    );
}

#[test]
fn the_implicit_system_using_carries_no_narrative() {
    let library = library(Options::default(), "library Foo version '1'");
    assert_eq!(library["usings"]["def"][0]["localIdentifier"], "System");
    assert_eq!(library["usings"]["def"][0]["annotation"], json!([]));
    assert_eq!(
        library["annotation"],
        json!([{"type": "Annotation", "t": [], "s": {"value": ["library Foo version '1'"]}}])
    );
}

#[test]
fn without_local_ids_narrative_keeps_its_text_and_drops_every_r() {
    let mut options = Options::default();
    options.local_ids = false;
    let library = library(options, HEADERS);
    assert!(!library.to_string().contains(r#""r":"#), "{library}");
    assert_eq!(
        library["usings"]["def"][0]["annotation"][0]["s"],
        json!({"value": ["// the system model\n", {"value": ["using System"]}]})
    );
    assert_eq!(
        library["includes"]["def"][0]["annotation"][0]["s"],
        json!({"value": ["include Lib version '2' called L"]})
    );
}

#[test]
fn with_narrative_off_the_elm_is_unchanged() {
    let mut options = Options::default();
    options.narrative = false;
    let compilation = compile_with(options.clone(), "library Foo version '1'");
    assert_eq!(
        to_json(&compilation.elm.unwrap()),
        r#"{"library":{"localId":"0","annotation":[],"identifier":{"id":"Foo","version":"1"},"schemaIdentifier":{"id":"urn:hl7-org:elm","version":"r1"},"usings":{"def":[{"localId":"1","localIdentifier":"System","uri":"urn:hl7-org:elm-types:r1","annotation":[]}]}}}"#
    );
    let library = library(options, HEADERS);
    assert_eq!(
        library["annotation"],
        json!([{"type": "Annotation", "t": [{"name": "author", "value": "Me"}]}])
    );
    assert_eq!(library["usings"]["def"][0]["annotation"], json!([]));
    assert_eq!(library["includes"]["def"][0]["annotation"], json!([]));
}

#[test]
fn carriage_returns_and_a_byte_order_mark_stay_out_of_narrative_bounds() {
    let text = "\u{feff}// c\r\nlibrary Foo\r\nusing System\r\n";
    let library = library(Options::default(), text);
    assert_eq!(
        library["annotation"][0]["s"],
        json!({"value": ["// c\r\nlibrary Foo"]})
    );
    assert_eq!(
        library["usings"]["def"][0]["annotation"][0]["s"],
        json!({"r": "1", "value": ["using System"]})
    );
}

/// Every kind of declaration but the library header, `using`, and `include`, with comments,
/// blank lines, and declarations over several lines.
const DECLARATIONS: &str = "\
library D version '1'

codesystem \"LOINC\": 'http://loinc.org'

// a value set
valueset \"VS\": 'http://example.org/vs'
  codesystems { \"LOINC\" }
code \"C\": '1234-5' from \"LOINC\" display 'c'
/* the concept */
concept \"K\": { \"C\" } display 'k'

/*
 * a parameter
 */
parameter P Interval<Integer>
  default Interval[1, 2]

context Unfiltered

// X is

//   one
define X:
  1

    + 2

define private function F(a Integer) returns Integer:
  a
define function G(b String) returns String: external
";

/// The narrative of the `index`th declaration in `section`.
fn narrative_of<'a>(library: &'a Value, section: &str, index: usize) -> &'a Value {
    let annotation = &library[section]["def"][index]["annotation"];
    assert_eq!(annotation.as_array().map(Vec::len), Some(1), "{annotation}");
    assert_eq!(annotation[0]["type"], "Annotation");
    assert_eq!(annotation[0]["t"], json!([]));
    &annotation[0]["s"]
}

#[test]
fn terminology_declarations_carry_narrative() {
    let library = library(Options::default(), DECLARATIONS);
    assert_eq!(library["codeSystems"]["def"][0]["localId"], "3");
    assert_eq!(
        narrative_of(&library, "codeSystems", 0),
        &json!({"r": "3", "value": ["codesystem \"LOINC\": 'http://loinc.org'"]})
    );
    assert_eq!(
        narrative_of(&library, "valueSets", 0),
        &json!({"value": [
            "// a value set\n",
            {"r": "4", "value": [
                "valueset \"VS\": 'http://example.org/vs'\n  codesystems { ",
                {"r": "5", "value": ["\"LOINC\""]},
                " }",
            ]},
        ]})
    );
    assert_eq!(
        narrative_of(&library, "codes", 0),
        &json!({"r": "6", "value": [
            "code \"C\": '1234-5' from ",
            {"r": "7", "value": ["\"LOINC\""]},
            " display 'c'",
        ]})
    );
    assert_eq!(
        narrative_of(&library, "concepts", 0),
        &json!({"value": [
            "/* the concept */\n",
            {"r": "8", "value": [
                "concept \"K\": { ",
                {"r": "9", "value": ["\"C\""]},
                " } display 'k'",
            ]},
        ]})
    );
}

#[test]
fn a_parameter_carries_narrative_with_its_type_and_default() {
    let library = library(Options::default(), DECLARATIONS);
    let parameter = &library["parameters"]["def"][0];
    assert_eq!(parameter["localId"], "10");
    assert_eq!(parameter["parameterTypeSpecifier"]["localId"], "18");
    assert_eq!(parameter["default"]["localId"], "15");
    assert_eq!(
        narrative_of(&library, "parameters", 0),
        &json!({"value": [
            "/*\n * a parameter\n */\n",
            {"r": "10", "value": [
                "parameter P ",
                {"r": "18", "value": ["Interval<", {"r": "21", "value": ["Integer"]}, ">"]},
                "\n  default ",
                {"r": "15", "value": [
                    "Interval[",
                    {"r": "13", "value": ["1"]},
                    ", ",
                    {"r": "14", "value": ["2"]},
                    "]",
                ]},
            ]},
        ]})
    );
}

#[test]
fn a_definition_carries_narrative_from_its_header_comment_across_blank_lines() {
    let library = library(Options::default(), DECLARATIONS);
    let define = &library["statements"]["def"][0];
    assert_eq!(
        (&define["name"], &define["localId"]),
        (&json!("X"), &json!("22"))
    );
    assert_eq!(define["expression"]["localId"], "25");
    assert_eq!(
        narrative_of(&library, "statements", 0),
        &json!({"value": [
            "// X is\n\n//   one\n",
            {"r": "22", "value": [
                "define X:\n  ",
                {"r": "25", "value": [
                    {"r": "23", "value": ["1"]},
                    "\n\n    + ",
                    {"r": "24", "value": ["2"]},
                ]},
            ]},
        ]})
    );
}

#[test]
fn functions_carry_narrative_with_their_operand_types() {
    let library = library(Options::default(), DECLARATIONS);
    let functions = &library["statements"]["def"];
    assert_eq!(functions[1]["localId"], "28");
    assert_eq!(
        functions[1]["operand"][0]["operandTypeSpecifier"]["localId"],
        "30"
    );
    assert_eq!(
        narrative_of(&library, "statements", 1),
        &json!({"r": "28", "value": [
            "define private function F(a ",
            {"r": "30", "value": ["Integer"]},
            ") returns Integer:\n  ",
            {"r": "31", "value": ["a"]},
        ]})
    );
    assert_eq!(functions[2]["external"], true);
    assert_eq!(
        narrative_of(&library, "statements", 2),
        &json!({"r": "32", "value": [
            "define function G(b ",
            {"r": "34", "value": ["String"]},
            ") returns String: external",
        ]})
    );
}

#[test]
fn a_context_and_its_subject_each_carry_narrative() {
    let library = library(Options::default(), DECLARATIONS);
    assert_eq!(library["contexts"]["def"][0]["localId"], "2");
    assert_eq!(
        narrative_of(&library, "contexts", 0),
        &json!({"r": "2", "value": ["context Unfiltered"]})
    );

    let text = "library Foo\nusing M\n\n// the subject\ncontext T\ndefine X: 1";
    let library = self::library(Options::default(), text);
    assert_eq!(library["contexts"]["def"][0]["localId"], "3");
    assert_eq!(
        narrative_of(&library, "contexts", 0),
        &json!({"value": ["// the subject\n", {"r": "3", "value": ["context T"]}]})
    );
    // The definition of the subject shares the declaration's text, and its Retrieve is written
    // by the `context` itself.
    let subject = &library["statements"]["def"][0];
    assert_eq!(
        (&subject["name"], &subject["localId"]),
        (&json!("T"), &json!("4"))
    );
    assert_eq!(subject["expression"]["operand"]["localId"], "5");
    assert_eq!(
        narrative_of(&library, "statements", 0),
        &json!({"value": [
            "// the subject\n",
            {"r": "4", "s": [{"r": "5", "value": ["context T"]}]},
        ]})
    );
    assert_eq!(
        narrative_of(&library, "statements", 1),
        &json!({"r": "9", "value": ["define X: ", {"r": "10", "value": ["1"]}]})
    );
}

#[test]
fn definitions_in_an_implicit_context_have_no_context_to_narrate() {
    let library = library(Options::default(), "library Foo\ndefine X: 1");
    assert!(library.get("contexts").is_none(), "{library}");
    assert_eq!(
        narrative_of(&library, "statements", 0),
        &json!({"r": "2", "value": ["define X: ", {"r": "3", "value": ["1"]}]})
    );
}

#[test]
fn tags_and_narrative_share_one_annotation() {
    let text = "library Foo\n/* @description: the answer\n @comment: tagged */\ndefine X: 42";
    let library = library(Options::default(), text);
    assert_eq!(
        library["statements"]["def"][0]["annotation"],
        json!([{
            "type": "Annotation",
            "t": [
                {"name": "description", "value": "the answer"},
                {"name": "comment", "value": "tagged"},
            ],
            "s": {"value": [
                "/* @description: the answer\n @comment: tagged */\n",
                {"r": "2", "value": ["define X: ", {"r": "3", "value": ["42"]}]},
            ]},
        }])
    );
}
