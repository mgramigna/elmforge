//! The public compile seam: Library text in, ELM JSON or Diagnostics out.

use elmforge::{
    Cache, Code, EmptyResolver, LibraryDependency, ModelDependency, Options, Severity, Source,
    compile, scan_dependencies, to_json,
};

fn compile_with(options: Options, text: &str) -> elmforge::Compilation {
    compile(
        &Source::new("Test.cql", text),
        &EmptyResolver,
        &Cache::new(options),
    )
}

#[test]
fn empty_library_emits_header_and_system_using() {
    let compilation = compile_with(Options::default(), "library Foo version '1'");
    assert!(
        compilation.diagnostics.is_empty(),
        "{:?}",
        compilation.diagnostics
    );
    assert_eq!(
        to_json(&compilation.elm.unwrap()),
        r#"{"library":{"localId":"0","annotation":[],"identifier":{"id":"Foo","version":"1"},"schemaIdentifier":{"id":"urn:hl7-org:elm","version":"r1"},"usings":{"def":[{"localId":"1","localIdentifier":"System","uri":"urn:hl7-org:elm-types:r1","annotation":[]}]}}}"#
    );
}

#[test]
fn local_ids_option_off_drops_them() {
    let mut options = Options::default();
    options.local_ids = false;
    let json = to_json(&compile_with(options, "library Foo").elm.unwrap());
    assert!(!json.contains(r#""localId""#), "{json}");
    assert!(json.contains(r#""identifier":{"id":"Foo"}"#), "{json}");
}

#[test]
fn syntax_error_yields_no_elm_and_a_located_diagnostic() {
    let compilation = compile_with(Options::default(), "library Bad version 1");
    assert!(compilation.elm.is_none());
    assert!(compilation.has_errors());
    assert_eq!(
        compilation.diagnostics.len(),
        1,
        "{:?}",
        compilation.diagnostics
    );
    let diagnostic = &compilation.diagnostics[0];
    assert_eq!(diagnostic.code, Code::UnexpectedToken);
    assert_eq!(diagnostic.severity, Severity::Error);
    assert_eq!(diagnostic.span.source.as_str(), "Test.cql");
    assert_eq!((diagnostic.span.start, diagnostic.span.end), (20, 21));
}

#[test]
fn missing_version_string_points_at_end_of_input() {
    let compilation = compile_with(Options::default(), "library Bad version");
    let codes: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.span.start, d.span.end))
        .collect();
    assert_eq!(codes, [(Code::UnexpectedToken, 19, 19)]);
}

#[test]
fn lexical_errors_are_diagnostics() {
    let compilation = compile_with(Options::default(), "library Foo version '1 /* x");
    assert!(compilation.elm.is_none());
    let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::UnterminatedLiteral]);

    let compilation = compile_with(Options::default(), "library Foo § ");
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.span.start, d.span.end))
        .collect();
    assert_eq!(found, [(Code::InvalidCharacter, 12, 14)]);
}

#[test]
fn syntax_not_yet_compiled_is_unsupported_not_a_syntax_error() {
    let compilation = compile_with(Options::default(), "library Foo\ndefine X: 1");
    assert!(compilation.elm.is_none());
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.span.start))
        .collect();
    assert_eq!(found, [(Code::Unsupported, 12)]);
}

#[test]
fn scans_using_and_include_declarations() {
    let dependencies = scan_dependencies(
        "library Measure version '1'\nusing FHIR version '4.0.1'\n\
         include FHIRHelpers version '4.0.1' called FH\ninclude Common.\"Shared Logic\"",
    );
    assert_eq!(
        dependencies.usings,
        [ModelDependency {
            name: "FHIR".to_owned(),
            version: Some("4.0.1".to_owned()),
        }]
    );
    assert_eq!(
        dependencies.includes,
        [
            LibraryDependency {
                namespace: None,
                name: "FHIRHelpers".to_owned(),
                version: Some("4.0.1".to_owned()),
            },
            LibraryDependency {
                namespace: Some("Common".to_owned()),
                name: "Shared Logic".to_owned(),
                version: None,
            },
        ]
    );
}
