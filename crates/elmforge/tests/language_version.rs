//! CQL 2.0 System functions follow the selected Language Version and local overloads
//! retain precedence (ADR 0010). The harness checks the pinned Conformance Suite.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, EmptyResolver, LanguageVersion, LibraryRequest, ModelInfoRequest,
    Options, Resolver, Severity, Source, compile, to_json,
};
use serde_json::Value;

const VERSIONS: [LanguageVersion; 2] = [LanguageVersion::V1_5, LanguageVersion::V2_0];

const INTEGER: &str = "{urn:hl7-org:elm-types:r1}Integer";

fn options(version: LanguageVersion) -> Options {
    let mut options = Options::default();
    options.language_version = version;
    options
}

fn compile_in(version: LanguageVersion, text: &str) -> Compilation {
    compile(
        &Source::new("Test.cql", text),
        &EmptyResolver,
        &Cache::new(options(version)),
    )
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

/// The ELM statements, from a compilation that produced ELM.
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

/// The element type name of a list's `resultTypeSpecifier`.
fn element_type(node: &Value) -> &Value {
    assert_eq!(node["resultTypeSpecifier"]["type"], "ListTypeSpecifier");
    &node["resultTypeSpecifier"]["elementType"]["name"]
}

#[test]
fn slice_is_gated_in_one_point_five_and_compiles_in_two_point_zero() {
    let text = "library Test\ndefine A: Slice({ 'a', 'b' })\n\
                define B: Slice({ 'a', 'b' }, 1)\ndefine C: Slice({ 'a', 'b' }, 0, null)";
    let calls = [
        "Slice({ 'a', 'b' })",
        "Slice({ 'a', 'b' }, 1)",
        "Slice({ 'a', 'b' }, 0, null)",
    ];

    let gated = compile_in(LanguageVersion::V1_5, text);
    assert!(gated.elm.is_none());
    let expected: Vec<_> = calls
        .iter()
        .map(|call| {
            let (start, end) = at(text, call, 0);
            (Code::LanguageVersionRequired, start, end)
        })
        .collect();
    assert_eq!(found(&gated), expected);
    let diagnostic = &gated.diagnostics[0];
    assert_eq!(diagnostic.code.as_str(), "version/required");
    assert_eq!(diagnostic.severity, Severity::Error);
    assert!(diagnostic.message.contains("Slice"), "{diagnostic:?}");
    assert!(diagnostic.message.contains("2.0"), "{diagnostic:?}");
    assert!(
        diagnostic
            .notes
            .iter()
            .any(|note| note.contains("--language-version 2.0")),
        "{diagnostic:?}"
    );

    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    for def in &defs {
        let slice = &def["expression"];
        assert_eq!(slice["type"], "Slice", "{slice}");
        assert_eq!(element_type(slice), "{urn:hl7-org:elm-types:r1}String");
    }
    let arity = |slice: &Value| slice["signature"].as_array().unwrap().len();
    // An omitted index is a null Integer that no source text wrote, and has no signature entry.
    let omitted = |index: &Value| {
        assert_eq!(index["type"], "Null", "{index}");
        assert_eq!(index["resultTypeName"], INTEGER, "{index}");
        assert!(index.get("locator").is_none(), "{index}");
    };
    let a = &defs[0]["expression"];
    assert_eq!(arity(a), 1);
    omitted(&a["startIndex"]);
    omitted(&a["endIndex"]);
    let b = &defs[1]["expression"];
    assert_eq!(arity(b), 2);
    assert_eq!(b["startIndex"]["value"], "1");
    omitted(&b["endIndex"]);
    // A written `null` is cast to Integer, as any null argument is.
    let c = &defs[2]["expression"];
    assert_eq!(arity(c), 3);
    assert_eq!(c["endIndex"]["type"], "As");
    assert_eq!(c["endIndex"]["asType"], INTEGER);
    assert_eq!(c["endIndex"]["operand"]["type"], "Null");
    assert!(c["endIndex"]["operand"].get("locator").is_some(), "{c}");
}

#[test]
fn slice_arguments_take_implicit_conversions() {
    let text = "library Test\ndefine L: List<Integer> { 1, 2 }\n\
                define A: Slice(L, 1, 2)\ndefine B: Slice({ 1, 2.5 }, 0)\n\
                define C: Slice({ 1, 'a' }, 0)\ndefine D: Slice(null, 1)";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let a = &defs[1]["expression"];
    assert_eq!(a["source"]["type"], "ExpressionRef");
    assert_eq!(element_type(a), INTEGER);
    let b = &defs[2]["expression"];
    assert_eq!(b["source"]["element"][0]["type"], "ToDecimal");
    assert_eq!(element_type(b), "{urn:hl7-org:elm-types:r1}Decimal");
    let c = &defs[3]["expression"];
    assert_eq!(
        c["resultTypeSpecifier"]["elementType"]["type"],
        "ChoiceTypeSpecifier"
    );
    let d = &defs[4]["expression"];
    assert_eq!(d["source"]["type"], "As");
    assert_eq!(element_type(d), "{urn:hl7-org:elm-types:r1}Any");
}

#[test]
fn an_invalid_slice_call_reports_its_arguments_under_both_versions() {
    let text = "library Test\ndefine A: Slice('a')\ndefine B: Slice({ 1 }, 'a')\n\
                define C: Slice({ 1 }, 1, 2, 3)\ndefine D: Slice()\ndefine E: Slice({ 1 }, 1.5)";
    let calls = [
        "Slice('a')",
        "Slice({ 1 }, 'a')",
        "Slice({ 1 }, 1, 2, 3)",
        "Slice()",
        "Slice({ 1 }, 1.5)",
    ];
    let expected: Vec<_> = calls
        .iter()
        .map(|call| {
            let (start, end) = at(text, call, 0);
            (Code::NoMatchingOverload, start, end)
        })
        .collect();
    for version in VERSIONS {
        let compilation = compile_in(version, text);
        assert_eq!(found(&compilation), expected, "{version:?}");
        let notes = &compilation.diagnostics[0].notes;
        assert_eq!(notes.len(), 3, "{notes:?}");
        // Under 1.5 the candidates say which version has them.
        let marked = notes.iter().all(|note| note.ends_with(" in CQL 2.0"));
        assert_eq!(marked, version == LanguageVersion::V1_5, "{notes:?}");
    }
}

#[test]
fn a_local_slice_takes_matching_calls_under_both_versions() {
    let text = "library Test\n\
                define function Slice(l List<Integer>, n Integer): l\n\
                define A: Slice({ 1, 2 }, 1)";
    for version in VERSIONS {
        let defs = clean(&compile_in(version, text));
        let call = &defs[1]["expression"];
        assert_eq!(call["type"], "FunctionRef", "{version:?}");
        assert_eq!(call["name"], "Slice");
        assert_eq!(call["operand"].as_array().unwrap().len(), 2);
    }
}

#[test]
fn a_local_slice_shadows_the_system_one_only_where_it_exists() {
    let text = "library Test\n\
                define function Slice(l List<Decimal>, n Integer): l\n\
                define A: Slice({ 1, 2 }, 1)";
    let (start, end) = at(text, "Slice", 1);
    let older = compile_in(LanguageVersion::V1_5, text);
    assert!(older.diagnostics.is_empty(), "{:?}", older.diagnostics);
    let newer = compile_in(LanguageVersion::V2_0, text);
    assert_eq!(found(&newer), [(Code::ShadowsSystem, start, end)]);
    for compilation in [older, newer] {
        let call = &statements(&compilation)[1]["expression"];
        assert_eq!(call["type"], "FunctionRef", "{call}");
        assert_eq!(call["operand"][0]["type"], "Query", "{call}");
    }
}

#[test]
fn a_call_no_local_slice_takes_falls_to_the_system_one() {
    let text = "library Test\n\
                define function Slice(l List<Integer>, n Integer): l\n\
                define A: Slice({ 1, 2 })\ndefine B: Slice('a')";
    let gated = at(text, "Slice({ 1, 2 })", 0);
    let local = at(text, "Slice", 0);
    let invalid = at(text, "Slice", 2);
    let compilation = compile_in(LanguageVersion::V1_5, text);
    assert_eq!(
        found(&compilation),
        [
            (Code::LanguageVersionRequired, gated.0, gated.1),
            // As before 2.0 existed: the Library's own overloads are the candidates.
            (Code::NoMatchingOverload, invalid.0, invalid.1),
        ]
    );
    assert_eq!(compilation.diagnostics[1].labels[0].span.start, local.0);

    let compilation = compile_in(LanguageVersion::V2_0, text);
    let (start, end) = at(text, "Slice('a')", 0);
    assert_eq!(
        found(&compilation),
        [(Code::NoMatchingOverload, start, end)]
    );
    let text = "library Test\n\
                define function Slice(l List<Integer>, n Integer): l\n\
                define A: Slice({ 1, 2 })";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    assert_eq!(defs[1]["expression"]["type"], "Slice");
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

fn compile_root(version: LanguageVersion, text: &str, libraries: &Libraries) -> Compilation {
    compile(
        &Source::new("Root.cql", text),
        libraries,
        &Cache::new(options(version)),
    )
}

#[test]
fn an_included_library_keeps_its_slice_and_follows_the_version() {
    const LIB: &str = "library Lib\n\
                       define function Slice(l List<Integer>, n Integer): l\n\
                       define S: Slice({ 1, 2 }, 1, 2)";
    let libraries = Libraries(&[("Lib", LIB)]);
    let text = "library Root\ninclude Lib called L\ndefine A: L.Slice({ 1 }, 1)\ndefine B: L.S";
    let (start, end) = at(LIB, "Slice({ 1, 2 }, 1, 2)", 0);
    let compilation = compile_root(LanguageVersion::V1_5, text, &libraries);
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.span.source.as_str(), d.code, d.span.start, d.span.end))
        .collect();
    assert_eq!(
        found,
        [("Lib.cql", Code::LanguageVersionRequired, start, end)]
    );

    let defs = clean(&compile_root(LanguageVersion::V2_0, text, &libraries));
    let call = &defs[0]["expression"];
    assert_eq!(call["type"], "FunctionRef");
    assert_eq!(call["libraryName"], "L");
    assert_eq!(call["name"], "Slice");
}

#[test]
fn a_qualified_slice_reaches_only_the_included_library() {
    let libraries = Libraries(&[(
        "Lib",
        "library Lib\ndefine function Slice(l List<Integer>, n Integer): l",
    )]);
    let text = "library Root\ninclude Lib called L\ndefine A: L.Slice({ 1 }, 1)\n\
                define B: L.Slice({ 1 })";
    let (start, end) = at(text, "Slice", 1);
    for version in VERSIONS {
        let compilation = compile_root(version, text, &libraries);
        assert_eq!(
            found(&compilation),
            [(Code::NoMatchingOverload, start, end)],
            "{version:?}"
        );
    }
}
