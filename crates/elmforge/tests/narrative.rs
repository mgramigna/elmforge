//! Source narrative (`Annotation.s`, ADR 0004) through the public compile seam.

use elmforge::{
    Cache, Compilation, LibraryRequest, ModelInfoRequest, Options, Resolver, Source, compile,
    to_json,
};
use serde_json::{Value, json};

/// Supplies one included Library, `Lib` version `2`.
struct LibResolver;

impl Resolver for LibResolver {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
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
