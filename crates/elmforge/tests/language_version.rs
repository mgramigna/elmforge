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
const STRING: &str = "{urn:hl7-org:elm-types:r1}String";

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

fn call_diagnostics(text: &str, calls: &[&str], code: Code) -> Vec<(Code, u32, u32)> {
    calls
        .iter()
        .map(|call| {
            let (start, end) = at(text, call, 0);
            (code, start, end)
        })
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
    let expected = call_diagnostics(text, &calls, Code::LanguageVersionRequired);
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
    let expected = call_diagnostics(text, &calls, Code::NoMatchingOverload);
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

/// The two operands of a binary node.
fn pair(node: &Value) -> (&Value, &Value) {
    let operands = node["operand"].as_array().unwrap();
    assert_eq!(operands.len(), 2, "{node}");
    (&operands[0], &operands[1])
}

/// A `Concatenate` the compiler wrote for a full match: no signature and no locator.
fn synthetic_concatenate(node: &Value) -> (&Value, &Value) {
    assert_eq!(node["type"], "Concatenate", "{node}");
    assert_eq!(node["resultTypeName"], STRING, "{node}");
    assert!(node["signature"].as_array().unwrap().is_empty(), "{node}");
    assert!(node.get("locator").is_none(), "{node}");
    pair(node)
}

/// The `(input, pattern)` of `MatchesFull` as ELM spells it:
/// `Matches(input, Concatenate(Concatenate('^(?:', pattern), ')$'))`.
fn full_match(node: &Value) -> (&Value, &Value) {
    assert_eq!(node["type"], "Matches", "{node}");
    assert_eq!(node["resultTypeName"], "{urn:hl7-org:elm-types:r1}Boolean");
    let signature: Vec<_> = node["signature"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ty| &ty["name"])
        .collect();
    assert_eq!(signature, [STRING, STRING], "{node}");
    let (input, anchored) = pair(node);
    let (opened, close) = synthetic_concatenate(anchored);
    let (open, pattern) = synthetic_concatenate(opened);
    for (literal, value) in [(open, "^(?:"), (close, ")$")] {
        assert_eq!(literal["type"], "Literal", "{literal}");
        assert_eq!(literal["value"], value, "{literal}");
        assert!(literal.get("locator").is_none(), "{literal}");
    }
    (input, pattern)
}

#[test]
fn matches_full_is_gated_in_one_point_five_and_compiles_in_two_point_zero() {
    let text = "library Test\ndefine A: MatchesFull('N8000123123', 'N[0-9]{10}')\n\
                define B: 'N8000123123'.matchesFull('N[0-9]{10}')";
    let calls = [
        "MatchesFull('N8000123123', 'N[0-9]{10}')",
        "'N8000123123'.matchesFull('N[0-9]{10}')",
    ];

    let gated = compile_in(LanguageVersion::V1_5, text);
    assert!(gated.elm.is_none());
    let expected = call_diagnostics(text, &calls, Code::LanguageVersionRequired);
    assert_eq!(found(&gated), expected);
    for diagnostic in &gated.diagnostics {
        assert!(diagnostic.message.contains("MatchesFull"), "{diagnostic:?}");
        assert!(diagnostic.message.contains("2.0"), "{diagnostic:?}");
    }

    for def in clean(&compile_in(LanguageVersion::V2_0, text)) {
        // The written operands keep their own nodes and locators.
        let (input, pattern) = full_match(&def["expression"]);
        assert_eq!(input["value"], "N8000123123", "{def}");
        assert_eq!(pattern["value"], "N[0-9]{10}", "{def}");
        assert!(input.get("locator").is_some(), "{def}");
        assert!(pattern.get("locator").is_some(), "{def}");
    }
}

#[test]
fn matches_keeps_its_unanchored_shape_under_both_versions() {
    let text = "library Test\ndefine A: Matches('ab', 'a')\ndefine B: 'ab'.matches('a')";
    for version in VERSIONS {
        for def in clean(&compile_in(version, text)) {
            let matches = &def["expression"];
            assert_eq!(matches["type"], "Matches", "{version:?}");
            let (input, pattern) = pair(matches);
            assert_eq!(input["value"], "ab", "{version:?}");
            assert_eq!(pattern["type"], "Literal", "{version:?}");
            assert_eq!(pattern["value"], "a", "{version:?}");
        }
    }
}

#[test]
fn a_full_match_wraps_the_whole_pattern_in_one_non_capturing_group() {
    // `^a|b$` would anchor each alternative alone, and `^(a|b)$` would renumber the captures.
    let patterns = ["a|b", "(a)|(b)c", r"(a)\1", "(?:x)+", ""];
    for pattern in patterns {
        let source = pattern.replace('\\', r"\\");
        let text = format!(
            "library Test\ndefine A: MatchesFull('a', '{source}')\n\
             define B: 'a'.matchesFull('{source}')"
        );
        for def in clean(&compile_in(LanguageVersion::V2_0, &text)) {
            assert_eq!(full_match(&def["expression"]).1["value"], pattern);
        }
    }
}

#[test]
fn a_full_match_keeps_computed_and_null_operands_intact() {
    let text = "library Test\ndefine P: 'a|b'\n\
                define A: MatchesFull(Lower('A'), P)\ndefine B: 'a'.matchesFull(P + 'c')\n\
                define C: MatchesFull(null, 'a')\ndefine D: 'a'.matchesFull(null)\n\
                define E: MatchesFull(null, null)";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let operands: Vec<_> = defs[1..]
        .iter()
        .map(|def| full_match(&def["expression"]))
        .collect();
    let (input, pattern) = operands[0];
    assert_eq!(input["type"], "Lower");
    assert_eq!(pattern["type"], "ExpressionRef");
    assert_eq!(pattern["name"], "P");
    // A written `+` keeps its own locator, unlike the synthetic `Concatenate`s around it.
    let pattern = operands[1].1;
    assert_eq!(pattern["type"], "Concatenate");
    assert!(pattern.get("locator").is_some(), "{pattern}");
    assert_eq!(pair(pattern).0["type"], "ExpressionRef");
    // A null operand is cast to String, as any null argument is, and propagates.
    let null = |operand: &Value| {
        assert_eq!(operand["type"], "As", "{operand}");
        assert_eq!(operand["asType"], STRING, "{operand}");
        assert_eq!(operand["operand"]["type"], "Null", "{operand}");
        assert!(operand["operand"].get("locator").is_some(), "{operand}");
    };
    null(operands[2].0);
    assert_eq!(operands[2].1["value"], "a");
    null(operands[3].1);
    null(operands[4].0);
    null(operands[4].1);
}

#[test]
fn an_invalid_matches_full_call_reports_its_arguments_under_both_versions() {
    let text = "library Test\ndefine A: MatchesFull('a')\ndefine B: MatchesFull('a', 1)\n\
                define C: MatchesFull('a', 'b', 'c')\ndefine D: 'a'.matchesFull(1)\n\
                define E: true.matchesFull('a')\ndefine F: 'a'.matchesFull()";
    let calls = [
        "MatchesFull('a')",
        "MatchesFull('a', 1)",
        "MatchesFull('a', 'b', 'c')",
        "'a'.matchesFull(1)",
        "true.matchesFull('a')",
        "'a'.matchesFull()",
    ];
    let expected = call_diagnostics(text, &calls, Code::NoMatchingOverload);
    for version in VERSIONS {
        let compilation = compile_in(version, text);
        assert!(compilation.elm.is_none());
        assert_eq!(found(&compilation), expected, "{version:?}");
        for diagnostic in &compilation.diagnostics {
            assert_eq!(diagnostic.notes.len(), 1, "{diagnostic:?}");
            let note = &diagnostic.notes[0];
            // Under 1.5 the candidate says which version has it.
            assert_eq!(
                note.ends_with(" in CQL 2.0"),
                version == LanguageVersion::V1_5,
                "{note}"
            );
        }
    }
}

#[test]
fn local_matches_full_functions_keep_their_one_point_five_meaning() {
    let text = "library Test\n\
                define function MatchesFull(s String, p String): s = p\n\
                define fluent function matchesFull(s String, p String): s = p\n\
                define A: MatchesFull('a', 'b')\ndefine B: 'a'.matchesFull('b')";
    let defs = clean(&compile_in(LanguageVersion::V1_5, text));
    for (def, name) in defs[2..].iter().zip(["MatchesFull", "matchesFull"]) {
        let call = &def["expression"];
        assert_eq!(call["type"], "FunctionRef", "{call}");
        assert_eq!(call["name"], name, "{call}");
        assert_eq!(call["operand"].as_array().unwrap().len(), 2, "{call}");
    }

    // A visible FHIRPath method takes precedence over a fluent function. The ordinary
    // call still chooses the Library's own overload.
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    assert_eq!(defs[2]["expression"]["type"], "FunctionRef");
    full_match(&defs[3]["expression"]);
}

#[test]
fn a_call_no_local_matches_full_takes_needs_two_point_zero() {
    let text = "library Test\n\
                define function MatchesFull(s String): s\n\
                define fluent function matchesFull(s String): s\n\
                define A: MatchesFull('a', 'b')\ndefine B: 'a'.matchesFull('b')";
    let calls = ["MatchesFull('a', 'b')", "'a'.matchesFull('b')"];
    let expected = call_diagnostics(text, &calls, Code::LanguageVersionRequired);
    assert_eq!(found(&compile_in(LanguageVersion::V1_5, text)), expected);
}

#[test]
fn matches_full_with_an_implicit_receiver_respects_one_point_five_functions() {
    let text = "library Test\ndefine A: { 'abc' }.where(matchesFull('a|b'))";
    let expected = call_diagnostics(text, &["matchesFull('a|b')"], Code::LanguageVersionRequired);
    assert_eq!(found(&compile_in(LanguageVersion::V1_5, text)), expected);
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let (input, pattern) = full_match(&defs[0]["expression"]["where"]);
    assert_eq!(input["type"], "AliasRef");
    assert_eq!(input["name"], "$this");
    assert_eq!(pattern["value"], "a|b");

    let local = "library Test\ndefine function matchesFull(s String): s = 'a'\n\
                 define A: { 'abc' }.where(matchesFull('a|b'))";
    let defs = clean(&compile_in(LanguageVersion::V1_5, local));
    let call = &defs[1]["expression"]["where"];
    assert_eq!(call["type"], "FunctionRef");
    assert_eq!(call["operand"].as_array().unwrap().len(), 1);
}

/// Each definition's expression, from a compilation with no Diagnostics.
fn expressions(compilation: &Compilation) -> Vec<Value> {
    clean(compilation)
        .into_iter()
        .map(|def| def["expression"].clone())
        .collect()
}

/// A binary node's two operands, after checking its ELM type.
fn operands<'a>(node: &'a Value, kind: &str) -> (&'a Value, &'a Value) {
    assert_eq!(node["type"], kind, "{node}");
    pair(node)
}

/// Asserts that every gated membership spelled by `needles` in `text`, in order, reports one
/// Language Version Diagnostic under 1.5 and no ELM.
fn assert_membership_gated(text: &str, needles: &[(&str, usize)]) {
    let gated = compile_in(LanguageVersion::V1_5, text);
    assert!(gated.elm.is_none());
    let expected: Vec<_> = needles
        .iter()
        .map(|&(needle, nth)| {
            let (start, end) = at(text, needle, nth);
            (Code::LanguageVersionRequired, start, end)
        })
        .collect();
    assert_eq!(found(&gated), expected, "{:?}", gated.diagnostics);
    for diagnostic in &gated.diagnostics {
        let spelling = &text[diagnostic.span.start as usize..diagnostic.span.end as usize];
        assert!(diagnostic.message.contains(spelling), "{diagnostic:?}");
        assert!(diagnostic.message.contains("CQL 2.0"), "{diagnostic:?}");
        assert!(diagnostic.message.contains("CQL 1.5"), "{diagnostic:?}");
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
fn equivalent_membership_is_gated_in_one_point_five() {
    let text = "library Test\n\
                define A: 'a' ~in { 'A' }\n\
                define B: { 'A' } ~contains 'a'\n\
                define C: { 1 } ~contains 1\n\
                define D: { { 1 } } ~contains { 1 }\n\
                define E: @2020 ~in day of { @2020 }\n\
                define F: if 1 ~in { 1 } then 1 else 2\n\
                define G: { true } ~contains null and true\n\
                define H: { 1 } ~contains Abs(-1)\n\
                define I: { 1 } ~contains F + 1";
    assert_membership_gated(
        text,
        &[
            ("~in", 0),
            ("~contains", 0),
            ("~contains", 1),
            ("~contains", 2),
            ("~in", 1),
            ("~in", 2),
            ("~contains", 3),
            ("~contains", 4),
            ("~contains", 5),
        ],
    );
}

#[test]
fn ambiguous_contains_needs_two_only_when_the_older_name_does_not_resolve() {
    let text = "library Test\ndefine X: 1\ndefine A: { 1 } ~contains X\n\
                define B: { 1 } ~contains -1\ndefine C: { 1 } ~contains(1)";
    assert_membership_gated(
        text,
        &[("~contains", 0), ("~contains", 1), ("~contains", 2)],
    );
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, text));
    for (expr, kind) in exprs[1..]
        .iter()
        .zip(["ExpressionRef", "Negate", "Literal"])
    {
        let (list, element) = operands(expr, "EquivalentContains");
        assert_eq!(list["type"], "List");
        assert_eq!(element["type"], kind);
    }

    for expression in [
        "{ 1 } ~ contains(1)",
        "{ 1 } ~contains",
        "{ 1 } ~contains(1, 2)",
    ] {
        let text = format!("library Test\ndefine A: {expression}");
        let compilation = compile_in(LanguageVersion::V1_5, &text);
        let (start, end) = at(&text, "contains", 0);
        assert_eq!(
            found(&compilation),
            [(Code::UnresolvedName, start, end)],
            "{expression}"
        );
    }
}

#[test]
fn local_equivalent_membership_functions_keep_their_meaning() {
    let text = "library Test\ndefine function EquivalentIn(x Integer, xs List<Integer>): x\n\
                define function EquivalentContains(xs List<Integer>, x Integer): x\n\
                define A: EquivalentIn(1, { 1 })\ndefine B: EquivalentContains({ 1 }, 1)";
    for version in VERSIONS {
        let exprs = expressions(&compile_in(version, text));
        for (expr, name) in exprs[2..]
            .iter()
            .zip(["EquivalentIn", "EquivalentContains"])
        {
            assert_eq!(expr["type"], "FunctionRef");
            assert_eq!(expr["name"], name);
            assert_eq!(expr["resultTypeName"], INTEGER);
        }
    }
}

#[test]
fn equivalent_membership_binds_like_in_and_contains() {
    // Looser than equality, tighter than `and`, and left-associative.
    let text = "library Test\n\
                define A: 1 = 1 ~in{ true }\n\
                define B: 1 ~in { 1 } and { 1 } ~contains 1\n\
                define C: 1 ~in { 1 } ~in { true }\n\
                define D: { true } ~contains 1 ~ 1\n\
                define E: 1 ~in { 1 } or not ({ 1 } ~contains 2)\n\
                define F: (1 ~in { 1 }) ~in { true }\n\
                define G: 1 in { 1 } ~in { true }";
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, text));
    let (left, _) = operands(&exprs[0], "EquivalentIn");
    assert_eq!(left["type"], "Equal");
    let (left, right) = operands(&exprs[1], "And");
    assert_eq!(left["type"], "EquivalentIn");
    assert_eq!(right["type"], "EquivalentContains");
    let (left, _) = operands(&exprs[2], "EquivalentIn");
    assert_eq!(left["type"], "EquivalentIn");
    let (_, right) = operands(&exprs[3], "EquivalentContains");
    assert_eq!(right["type"], "Equivalent");
    let (left, right) = operands(&exprs[4], "Or");
    assert_eq!(left["type"], "EquivalentIn");
    assert_eq!(right["type"], "Not");
    assert_eq!(right["operand"]["type"], "EquivalentContains");
    let (left, _) = operands(&exprs[5], "EquivalentIn");
    assert_eq!(left["type"], "EquivalentIn");
    let (left, _) = operands(&exprs[6], "EquivalentIn");
    assert_eq!(left["type"], "In");
}

#[test]
fn ordinary_membership_and_equivalence_keep_their_meaning_under_both_versions() {
    let text = "library Test\n\
                define A: 1 in { 1 }\n\
                define B: { 1 } contains 1\n\
                define C: 1 ~ 1\n\
                define D: 1 ~ 1 in { true }\n\
                define E: 1 !~ 2";
    for version in VERSIONS {
        let exprs = expressions(&compile_in(version, text));
        operands(&exprs[0], "In");
        operands(&exprs[1], "Contains");
        operands(&exprs[2], "Equivalent");
        let (left, _) = operands(&exprs[3], "In");
        assert_eq!(left["type"], "Equivalent");
        assert_eq!(exprs[4]["type"], "Not");
        operands(&exprs[4]["operand"], "Equivalent");
    }
}

#[test]
fn names_that_start_with_in_or_contains_stay_names_after_a_tilde() {
    let text = "library Test\n\
                define inside: 1\ndefine containsOne: 1\ndefine in_: 1\ndefine contains2: 1\n\
                define A: 1 ~inside\ndefine B: 1 ~containsOne\n\
                define C: 1 ~in_\ndefine D: 1 ~contains2\n\
                define E: 1 ~ contains2";
    for version in VERSIONS {
        let exprs = expressions(&compile_in(version, text));
        for (expr, name) in
            exprs[4..]
                .iter()
                .zip(["inside", "containsOne", "in_", "contains2", "contains2"])
        {
            let (_, right) = operands(expr, "Equivalent");
            assert_eq!(right["type"], "ExpressionRef", "{expr}");
            assert_eq!(right["name"], name, "{expr}");
        }
    }
}

#[test]
fn one_point_five_keeps_tilde_contains_where_contains_is_a_name() {
    // Under 1.5, `contains` is a name, so `~contains` is `~` and a reference, a call, or a
    // query source. Under 2.0 the same text is the operator.
    let text = "library Test\n\
                define \"contains\": 1\n\
                define function contains(x Integer): x\n\
                define A: 1 ~contains\n\
                define B: 1 ~contains(1)\n\
                define C: (1 ~contains) = true\n\
                define D: 2 ~contains + 1";
    let exprs = expressions(&compile_in(LanguageVersion::V1_5, text));
    let (_, right) = operands(&exprs[2], "Equivalent");
    assert_eq!(right["type"], "ExpressionRef");
    assert_eq!(right["name"], "contains");
    let (_, right) = operands(&exprs[3], "Equivalent");
    assert_eq!(right["type"], "FunctionRef");
    assert_eq!(right["name"], "contains");
    let (left, _) = operands(&exprs[4], "Equal");
    operands(left, "Equivalent");
    let (_, right) = operands(&exprs[5], "Equivalent");
    assert_eq!(right["type"], "Add");

    let operator = "library Test\ndefine B: { 1 } ~contains(1)\ndefine D: { 1 } ~contains + 1";
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, operator));
    let (list, element) = operands(&exprs[0], "EquivalentContains");
    assert_eq!(list["type"], "List");
    assert_eq!(element["value"], "1");
    let (_, element) = operands(&exprs[1], "EquivalentContains");
    assert_eq!(element["type"], "Literal");

    // Under 2.0, a bare `~contains` is the operator, so its missing right operand is a
    // syntax error; a space restores the name.
    let bare = "library Test\ndefine \"contains\": 1\ndefine A: 1 ~contains";
    let syntax = compile_in(LanguageVersion::V2_0, bare);
    assert!(syntax.elm.is_none());
    assert_eq!(
        syntax
            .diagnostics
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>(),
        [Code::UnexpectedToken]
    );
}

#[test]
fn a_spaced_tilde_before_in_is_not_the_two_point_zero_operator() {
    let text = "library Test\ndefine A: 1 ~ in { 1 }";
    for version in VERSIONS {
        let compilation = compile_in(version, text);
        let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, [Code::UnexpectedToken], "{version}");
    }
}

#[test]
fn one_point_five_reads_tilde_contains_before_an_alias_as_a_query() {
    let text = "library Test\ndefine \"contains\": { 1 }\ndefine A: { 1 } ~contains C";
    let exprs = expressions(&compile_in(LanguageVersion::V1_5, text));
    let (_, right) = operands(&exprs[1], "Equivalent");
    assert_eq!(right["type"], "Query", "{right}");
    assert_eq!(right["source"][0]["alias"], "C", "{right}");
}
