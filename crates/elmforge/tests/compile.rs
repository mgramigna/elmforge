//! The public compile seam: Library text in, ELM JSON or Diagnostics out.

use std::fmt::Write as _;

use elmforge::{
    Cache, Code, Compilation, EmptyResolver, LibraryDependency, ModelDependency, Options, Severity,
    Source, compile, scan_dependencies, to_json,
};

fn compile_with(options: Options, text: &str) -> Compilation {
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
    let compilation = compile_with(Options::default(), "library Foo\ndefine X: 1 overlaps {1}");
    assert!(compilation.elm.is_none());
    assert_eq!(found(&compilation), [(Code::Unsupported, 24, 32)]);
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

#[cfg(test)]
fn found(compilation: &Compilation) -> Vec<(Code, u32, u32)> {
    compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.span.start, d.span.end))
        .collect()
}

#[cfg(test)]
/// The byte range of the `nth` occurrence (from 0) of `needle` in `text`.
fn at(text: &str, needle: &str, nth: usize) -> (u32, u32) {
    let start = text.match_indices(needle).nth(nth).unwrap().0;
    let start = u32::try_from(start).unwrap();
    (start, start + u32::try_from(needle.len()).unwrap())
}

#[cfg(test)]
fn json(compilation: &Compilation) -> serde_json::Value {
    assert!(
        compilation.diagnostics.is_empty(),
        "{:?}",
        compilation.diagnostics
    );
    serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap()
}

#[test]
fn definitions_and_literals_emit_statements() {
    let text = "library Foo\ndefine B: (true)\ndefine private N: null\ndefine R: B";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = library["statements"]["def"].as_array().unwrap();
    assert_eq!(defs.len(), 3);
    assert_eq!(
        defs[0],
        serde_json::json!({
            "localId": "2", "locator": "2:1-2:16",
            "resultTypeName": "{urn:hl7-org:elm-types:r1}Boolean",
            "name": "B", "context": "Unfiltered", "accessLevel": "Public", "annotation": [],
            "expression": {
                "type": "Literal", "localId": "3", "locator": "2:11-2:16",
                "resultTypeName": "{urn:hl7-org:elm-types:r1}Boolean",
                "valueType": "{urn:hl7-org:elm-types:r1}Boolean", "value": "true",
                "annotation": [],
            },
        })
    );
    assert_eq!(defs[1]["accessLevel"], "Private");
    assert_eq!(defs[1]["expression"]["type"], "Null");
    assert_eq!(
        defs[1]["expression"]["resultTypeName"],
        "{urn:hl7-org:elm-types:r1}Any"
    );
    assert_eq!(defs[2]["expression"]["type"], "ExpressionRef");
    assert_eq!(defs[2]["expression"]["name"], "B");
    assert_eq!(
        defs[2]["resultTypeName"],
        "{urn:hl7-org:elm-types:r1}Boolean"
    );
}

#[test]
fn forward_references_take_the_type_of_their_target() {
    let text = "library Foo\ndefine A: \"B\"\ndefine \"B\": C\ndefine C: 'c'";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let names: Vec<_> = library["statements"]["def"]
        .as_array()
        .unwrap()
        .iter()
        .map(|def| (def["name"].clone(), def["resultTypeName"].clone()))
        .collect();
    let string = serde_json::json!("{urn:hl7-org:elm-types:r1}String");
    assert_eq!(
        names,
        [
            ("A".into(), string.clone()),
            ("B".into(), string.clone()),
            ("C".into(), string)
        ]
    );
}

#[test]
fn a_cycle_is_reported_once_at_the_reference_that_closes_it() {
    let text = "library Foo\ndefine A: B\ndefine B: (A)\ndefine C: A\ndefine D: D";
    let compilation = compile_with(Options::default(), text);
    assert!(compilation.elm.is_none());
    let (b, _) = at(text, "B", 0);
    let (d, _) = at(text, "D", 1);
    assert_eq!(
        found(&compilation),
        [
            (Code::CircularReference, b, b + 1),
            (Code::CircularReference, d, d + 1),
        ]
    );
    let chain = &compilation.diagnostics[0].labels;
    assert_eq!(chain.len(), 1);
    let (a_in_b, _) = at(text, "A", 1);
    assert_eq!(
        (chain[0].span.start, chain[0].span.end),
        (a_in_b, a_in_b + 1)
    );
}

#[test]
fn duplicate_names_are_diagnosed_at_the_second_declaration() {
    let text = "library Foo\ndefine A: 1\ndefine \"A\": 2\ndefine B: A";
    let compilation = compile_with(Options::default(), text);
    let (second, end) = at(text, "\"A\"", 0);
    assert_eq!(found(&compilation), [(Code::DuplicateName, second, end)]);
    let (first, _) = at(text, "A", 0);
    assert_eq!(compilation.diagnostics[0].labels[0].span.start, first);
}

#[test]
fn a_syntax_error_leaves_the_other_definitions_checked() {
    let text = "library Foo\ndefine A: (1\ndefine B: A\ndefine C: B\ndefine D: Nope\ndefine E: 1";
    let compilation = compile_with(Options::default(), text);
    let (define_b, define_b_end) = at(text, "define", 1);
    let (nope, nope_end) = at(text, "Nope", 0);
    assert_eq!(
        found(&compilation),
        [
            (Code::UnexpectedToken, define_b, define_b_end),
            (Code::UnresolvedName, nope, nope_end),
        ]
    );
}

#[test]
fn unsupported_declarations_still_register_their_names() {
    let text = "library Foo\nparameter P Interval<Integer>\ndefine A: P";
    let compilation = compile_with(Options::default(), text);
    let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::Unsupported]);
}

#[cfg(test)]
/// Runs `f` on a thread with a 1 MiB stack, Rust's `wasm32` default (ADR 0009).
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

#[cfg(test)]
fn nested(levels: usize) -> String {
    let parens = levels - 1;
    format!(
        "library Deep\ndefine X: {}1{}",
        "(".repeat(parens),
        ")".repeat(parens)
    )
}

#[test]
fn nesting_256_deep_compiles_on_a_small_stack() {
    let compilation = on_small_stack(|| compile_with(Options::default(), &nested(256)));
    assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
}

#[test]
fn nesting_257_deep_is_a_diagnostic() {
    let text = nested(257);
    let compilation = on_small_stack({
        let text = text.clone();
        move || compile_with(Options::default(), &text)
    });
    let (one, end) = at(&text, "1", 0);
    assert_eq!(found(&compilation), [(Code::NestingTooDeep, one, end)]);
}

#[test]
fn a_long_reference_chain_compiles_on_a_small_stack() {
    let mut text = "library Chain\ndefine D0: 0\n".to_owned();
    for i in 1..2000 {
        writeln!(text, "define D{i}: D{}", i - 1).unwrap();
    }
    let compilation = on_small_stack(move || compile_with(Options::default(), &text));
    assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
}

#[test]
fn a_long_cycle_is_a_diagnostic_on_a_small_stack() {
    let mut text = "library Chain\ndefine D0: D1999\n".to_owned();
    for i in 1..2000 {
        writeln!(text, "define D{i}: D{}", i - 1).unwrap();
    }
    let compilation = on_small_stack(move || compile_with(Options::default(), &text));
    assert!(compilation.elm.is_none());
    assert_eq!(
        compilation.diagnostics.len(),
        1,
        "{:?}",
        compilation.diagnostics
    );
}

#[cfg(test)]
/// Removes every `key` field, at any depth.
fn without(value: &mut serde_json::Value, keys: &[&str]) {
    match value {
        serde_json::Value::Object(fields) => {
            fields.retain(|key, _| !keys.contains(&key.as_str()));
            fields.values_mut().for_each(|v| without(v, keys));
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| without(v, keys)),
        _ => {}
    }
}

#[cfg(test)]
/// Empties every `key` array, at any depth.
fn emptied(value: &mut serde_json::Value, key: &str) {
    match value {
        serde_json::Value::Object(fields) => {
            for (name, field) in fields.iter_mut() {
                if name == key {
                    *field = serde_json::json!([]);
                } else {
                    emptied(field, key);
                }
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(|v| emptied(v, key)),
        _ => {}
    }
}

/// An option turned off, and the fields that turning it off should remove.
type MetadataCase = (fn(&mut Options), &'static [&'static str]);

#[test]
fn each_metadata_option_removes_exactly_its_fields() {
    let text = "library Foo version '1'\ndefine A: 1\ndefine B: (A)\ndefine C: null\ndefine D: 'd'\n\
                define E: not C and true";
    let full = json(&compile_with(Options::default(), text));
    let cases: [MetadataCase; 3] = [
        (|o| o.local_ids = false, &["localId"]),
        (|o| o.locators = false, &["locator"]),
        (
            |o| o.result_types = false,
            &["resultTypeName", "resultTypeSpecifier"],
        ),
    ];
    for (turn_off, fields) in cases {
        let mut options = Options::default();
        turn_off(&mut options);
        let mut expected = full.clone();
        without(&mut expected, fields);
        assert_eq!(json(&compile_with(options, text)), expected, "{fields:?}");
    }
    // Every ELM list is written even when empty, so a dropped signature is `[]`.
    let mut options = Options::default();
    options.signatures = false;
    let mut expected = full.clone();
    emptied(&mut expected, "signature");
    assert_eq!(json(&compile_with(options, text)), expected, "signature");
    for field in ["localId", "locator", "resultTypeName", "signature"] {
        assert!(full.to_string().contains(field), "{field}");
    }
}

#[test]
fn a_leading_byte_order_mark_is_accepted() {
    let compilation = compile_with(Options::default(), "\u{feff}library Foo\ndefine A: 1");
    let library = &json(&compilation)["library"];
    assert_eq!(library["statements"]["def"][0]["locator"], "2:1-2:11");
}

#[test]
fn unicode_whitespace_is_a_targeted_diagnostic() {
    let text = "library Foo\ndefine A:\u{a0}1";
    let compilation = compile_with(Options::default(), text);
    let (start, end) = at(text, "\u{a0}", 0);
    assert_eq!(found(&compilation), [(Code::InvalidCharacter, start, end)]);
}

#[test]
fn language_version_two_reserves_its_soft_keywords() {
    let text = "library Foo\ndefine type: 1";
    assert!(compile_with(Options::default(), text).elm.is_some());
    let mut options = Options::default();
    options.language_version = elmforge::LanguageVersion::V2_0;
    let compilation = compile_with(options, text);
    let (start, end) = at(text, "type", 0);
    assert_eq!(found(&compilation), [(Code::UnexpectedToken, start, end)]);
    assert_eq!(
        compilation.diagnostics[0].suggestions[0].replacement,
        "\"type\""
    );
}

/// The Reference Translator rejects this (it registers delimited names with their backticks
/// before translating), but CQL 1.5.3 makes every spelling of a name the same name.
#[test]
fn a_forward_reference_to_a_delimited_name_resolves() {
    let text = "library Foo\ndefine A: `B`\ndefine `B`: 1";
    let library = &json(&compile_with(Options::default(), text))["library"];
    assert_eq!(library["statements"]["def"][0]["expression"]["name"], "B");
}

#[test]
fn a_call_with_no_matching_overload_is_reported_once() {
    let text = "library Foo\ndefine X: 1 and true\ndefine Y: X or true\ndefine Z: not 'a'\n\
                define W: not (X and Z)";
    let compilation = compile_with(Options::default(), text);
    assert!(compilation.elm.is_none());
    let (x, _) = at(text, "1 and true", 0);
    let (z, _) = at(text, "not 'a'", 0);
    assert_eq!(
        found(&compilation),
        [
            (Code::NoMatchingOverload, x, x + 10),
            (Code::NoMatchingOverload, z, z + 7),
        ]
    );
}

#[test]
fn null_operands_are_cast_to_boolean() {
    let text = "library Foo\ndefine A: null and true";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let and = &library["statements"]["def"][0]["expression"];
    assert_eq!(and["type"], "And");
    let cast = &and["operand"][0];
    assert_eq!(cast["type"], "As");
    assert_eq!(cast["asType"], "{urn:hl7-org:elm-types:r1}Boolean");
    assert_eq!(cast["operand"]["type"], "Null");
    // An inserted conversion has no source of its own.
    assert!(cast.get("locator").is_none());
}

/// Each statement keyed by name, without the ids and locators that depend on source position.
#[cfg(test)]
fn statements_by_name(text: &str) -> std::collections::BTreeMap<String, serde_json::Value> {
    let mut library = json(&compile_with(Options::default(), text));
    without(&mut library, &["localId", "locator"]);
    library["library"]["statements"]["def"]
        .as_array()
        .unwrap()
        .iter()
        .map(|def| (def["name"].as_str().unwrap().to_owned(), def.clone()))
        .collect()
}

#[test]
fn resolution_does_not_depend_on_definition_order() {
    let defs = [
        "define N: null",
        "define A: N and true",
        "define B: true or N",
        "define C: not (A xor N)",
        "define D: N implies N",
    ];
    let forward = format!("library Foo\n{}", defs.join("\n"));
    let mut reversed = defs;
    reversed.reverse();
    let reversed = format!("library Foo\n{}", reversed.join("\n"));
    assert_eq!(statements_by_name(&forward), statements_by_name(&reversed));
}

#[test]
fn a_256_deep_operator_chain_compiles_and_serializes_on_a_small_stack() {
    // 255 operators nest the first operand 256 levels deep; each `null` adds an `As`.
    let chain = format!("library Deep\ndefine X: null{}", " and null".repeat(255));
    let prefix = format!("library Deep\ndefine X: {}null", "not ".repeat(255));
    for text in [chain, prefix] {
        let json = on_small_stack(move || {
            let compilation = compile_with(Options::default(), &text);
            compilation
                .elm
                .as_ref()
                .map(to_json)
                .ok_or(compilation.diagnostics)
        });
        assert!(json.is_ok(), "{json:?}");
    }
}

#[test]
fn a_257_deep_operator_chain_is_a_diagnostic() {
    let text = format!("library Deep\ndefine X: true{}", " and true".repeat(256));
    let (last, end) = at(&text, "and", 255);
    let compilation = on_small_stack(move || compile_with(Options::default(), &text));
    assert_eq!(found(&compilation), [(Code::NestingTooDeep, last, end)]);
}

#[test]
fn an_integer_literal_outside_32_bits_is_an_error() {
    for literal in ["2147483648", "+2147483648", "-2147483649", "-(2147483648)"] {
        let text = format!("library Foo\ndefine A: {literal}\ndefine B: 1");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_none(), "{literal}");
        let digits = literal
            .trim_start_matches(['+', '-', '('])
            .trim_end_matches(')');
        let (start, end) = at(&text, digits, 0);
        assert_eq!(
            found(&compilation),
            [(Code::LiteralOutOfRange, start, end)],
            "{literal}"
        );
    }
}

#[test]
fn the_most_negative_integer_is_a_negated_literal() {
    let text = "library Foo\ndefine A: -2147483648\ndefine B: 2147483647";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let negate = &library["statements"]["def"][0]["expression"];
    assert_eq!(negate["type"], "Negate");
    assert_eq!(negate["operand"]["value"], "2147483648");
}

#[test]
fn mixed_integer_and_decimal_operands_convert_the_integer() {
    let text = "library Foo\ndefine A: 1 + 2.0\ndefine B: Ceiling(1)\ndefine C: 1.0 != 1";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    let add = &defs[0]["expression"];
    assert_eq!(add["type"], "Add");
    assert_eq!(add["operand"][0]["type"], "ToDecimal");
    assert_eq!(add["operand"][0]["operand"]["value"], "1");
    assert_eq!(add["operand"][1]["type"], "Literal");
    assert_eq!(add["resultTypeName"], "{urn:hl7-org:elm-types:r1}Decimal");
    let ceiling = &defs[1]["expression"];
    assert_eq!(ceiling["operand"]["type"], "ToDecimal");
    assert_eq!(
        ceiling["resultTypeName"],
        "{urn:hl7-org:elm-types:r1}Integer"
    );
    // `!=` is `Not(Equal)`, with the conversion inside.
    let not = &defs[2]["expression"];
    assert_eq!(not["type"], "Not");
    assert_eq!(not["operand"]["type"], "Equal");
    assert_eq!(not["operand"]["operand"][1]["type"], "ToDecimal");
}

#[test]
fn between_compares_a_copy_of_its_operand_with_each_bound() {
    let text = "library Foo\ndefine A: 1 between 0.5 and 2";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let and = &library["statements"]["def"][0]["expression"];
    assert_eq!(and["type"], "And");
    let (lower, upper) = (&and["operand"][0], &and["operand"][1]);
    assert_eq!(lower["type"], "GreaterOrEqual");
    assert_eq!(upper["type"], "LessOrEqual");
    // Each comparison resolves on its own: only the Decimal bound converts the operand.
    assert_eq!(lower["operand"][0]["type"], "ToDecimal");
    assert_eq!(upper["operand"][0]["type"], "Literal");
}

#[test]
fn nested_between_cannot_grow_without_bound() {
    let mut body = "1".to_owned();
    for _ in 0..24 {
        body = format!("if ({body}) between 0 and 2 then 1 else 0");
    }
    let text = format!("library Foo\ndefine A: {body}");
    let compilation = compile_with(Options::default(), &text);
    let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::ExpressionTooLarge]);
}

#[test]
fn minimum_and_maximum_need_a_type_with_a_range() {
    let text = "library Foo\ndefine A: minimum Integer\ndefine B: maximum Boolean";
    let compilation = compile_with(Options::default(), text);
    let (start, end) = at(text, "Boolean", 0);
    assert_eq!(found(&compilation), [(Code::TypeMismatch, start, end)]);
    let library = &json(&compile_with(
        Options::default(),
        "library Foo\ndefine A: maximum System.Time",
    ))["library"];
    let max = &library["statements"]["def"][0]["expression"];
    assert_eq!(max["type"], "MaxValue");
    assert_eq!(max["valueType"], "{urn:hl7-org:elm-types:r1}Time");
}

#[test]
fn parameters_and_terminology_emit_their_definitions() {
    let text = "library Foo\nparameter P Decimal default 5\nprivate parameter L List<Integer>\n\
                codesystem CS: 'urn:cs' version '1'\nvalueset VS: 'urn:vs' codesystems { CS }\n\
                code C: 'c' from CS display 'See'\nconcept K: { C }\n\
                define A: P\ndefine B: VS\ndefine D: K";
    let library = json(&compile_with(Options::default(), text));
    let library = &library["library"];
    let p = &library["parameters"]["def"][0];
    assert_eq!(p["resultTypeName"], "{urn:hl7-org:elm-types:r1}Decimal");
    assert_eq!(p["default"]["type"], "ToDecimal");
    assert_eq!(
        p["parameterTypeSpecifier"]["name"],
        "{urn:hl7-org:elm-types:r1}Decimal"
    );
    let l = &library["parameters"]["def"][1];
    assert_eq!(l["accessLevel"], "Private");
    assert_eq!(l["parameterTypeSpecifier"]["type"], "ListTypeSpecifier");
    assert_eq!(library["codeSystems"]["def"][0]["version"], "1");
    assert_eq!(
        library["valueSets"]["def"][0]["codeSystem"][0]["name"],
        "CS"
    );
    assert_eq!(library["codes"]["def"][0]["codeSystem"]["name"], "CS");
    assert_eq!(library["codes"]["def"][0]["display"], "See");
    assert_eq!(library["concepts"]["def"][0]["code"][0]["name"], "C");
    let statements = &library["statements"]["def"];
    assert_eq!(statements[0]["expression"]["type"], "ParameterRef");
    assert_eq!(statements[1]["expression"]["type"], "ValueSetRef");
    assert_eq!(statements[1]["expression"]["preserve"], true);
    assert_eq!(statements[2]["expression"]["type"], "ConceptRef");
}

#[test]
fn a_parameter_default_must_be_computable_at_compile_time() {
    let text = "library Foo\nparameter P Integer default X\nparameter Q default P + 1\n\
                define X: 1";
    let compilation = compile_with(Options::default(), text);
    assert_eq!(
        found(&compilation),
        [
            (
                Code::NonConstantDefault,
                at(text, "X", 0).0,
                at(text, "X", 0).1
            ),
            (
                Code::NonConstantDefault,
                at(text, "P", 1).0,
                at(text, "P", 1).1
            ),
        ]
    );
    assert_eq!(
        Code::NonConstantDefault.as_str(),
        "parameter/non-constant-default"
    );
}

#[test]
fn a_parameter_needs_a_type_or_a_default_of_its_type() {
    let text = "library Foo\nparameter P\ndefine X: P";
    let compilation = compile_with(Options::default(), text);
    let (start, _) = at(text, "parameter P", 0);
    assert_eq!(
        found(&compilation),
        [(Code::MissingType, start, start + 11)]
    );
    assert_eq!(Code::MissingType.as_str(), "type/missing");

    let text = "library Foo\nparameter P Integer default 'a'\ndefine X: P + 1";
    let compilation = compile_with(Options::default(), text);
    let (start, end) = at(text, "'a'", 0);
    assert_eq!(found(&compilation), [(Code::TypeMismatch, start, end)]);
}

#[test]
fn terminology_references_must_name_an_earlier_declaration_of_the_right_kind() {
    let text = "library Foo\ncodesystem CS: 'urn:cs'\ncode C: 'x' from Nope\n\
                concept K: { CS }\ncode Early: 'y' from Late\ncodesystem Late: 'urn:late'";
    let compilation = compile_with(Options::default(), text);
    let span = |needle: &str, nth| at(text, needle, nth);
    assert_eq!(
        found(&compilation),
        [
            (Code::UnresolvedName, span("Nope", 0).0, span("Nope", 0).1),
            (Code::UnresolvedName, span("CS", 1).0, span("CS", 1).1),
            (Code::UnresolvedName, span("Late", 0).0, span("Late", 0).1),
        ]
    );
}

#[test]
fn message_takes_the_type_of_its_source() {
    let text = "library Foo\ndefine M: Message({1, 2}, true, '1', 'Trace', 'm')";
    let library = json(&compile_with(Options::default(), text));
    let message = &library["library"]["statements"]["def"][0]["expression"];
    assert_eq!(message["type"], "Message");
    assert_eq!(message["resultTypeSpecifier"]["type"], "ListTypeSpecifier");
    assert_eq!(message["severity"]["value"], "Trace");
}

#[test]
fn functions_emit_function_defs_and_refs() {
    let text = "library Foo\ndefine function F(x Integer): x + 1\n\
                define fluent function G(x Decimal) returns Decimal: x\n\
                define function E(s String) returns Boolean: external\n\
                define A: F(1)\ndefine B: 1.G()\ndefine C: E('s')";
    let library = json(&compile_with(Options::default(), text));
    let defs = &library["library"]["statements"]["def"];
    assert_eq!(defs[0]["type"], "FunctionDef");
    assert_eq!(defs[0]["operand"][0]["name"], "x");
    assert_eq!(defs[0]["expression"]["operand"][0]["type"], "OperandRef");
    assert_eq!(defs[1]["fluent"], true);
    assert_eq!(defs[2]["external"], true);
    assert!(defs[2].get("expression").is_none());
    assert_eq!(defs[3]["expression"]["type"], "FunctionRef");
    // The fluent receiver is the first operand, converted to the operand type.
    let fluent = &defs[4]["expression"];
    assert_eq!(fluent["name"], "G");
    assert_eq!(fluent["operand"][0]["type"], "ToDecimal");
    assert_eq!(
        defs[5]["expression"]["resultTypeName"],
        "{urn:hl7-org:elm-types:r1}Boolean"
    );
}

#[test]
fn function_errors_have_stable_codes_and_spans() {
    let cases: [(&str, &str, usize, Code); 6] = [
        (
            "library Foo\ndefine function F(x Integer): 1\ndefine function F(y Integer): 2",
            "F",
            2,
            Code::DuplicateSignature,
        ),
        (
            "library Foo\ndefine function F(x Integer): 1\ndefine X: 1.F()",
            "F",
            2,
            Code::NotFluent,
        ),
        (
            "library Foo\ndefine function F(n Integer) returns Integer: F(n)",
            "F",
            2,
            Code::CircularReference,
        ),
        (
            "library Foo\ndefine function F(): external",
            "define function F(): external",
            0,
            Code::MissingType,
        ),
        (
            "library Foo\ndefine function F() returns Integer: 1.5",
            "1.5",
            0,
            Code::TypeMismatch,
        ),
        (
            "library Foo\ndefine function F(x Integer): x\ndefine function F(x Decimal): x\n\
             define X: F(null)",
            "F",
            3,
            Code::AmbiguousCall,
        ),
    ];
    for (text, needle, nth, code) in cases {
        let compilation = compile_with(Options::default(), text);
        let (start, end) = at(text, needle, nth);
        assert_eq!(found(&compilation), [(code, start, end)], "{text}");
    }
    assert_eq!(
        Code::DuplicateSignature.as_str(),
        "name/duplicate-signature"
    );
    assert_eq!(Code::NotFluent.as_str(), "name/not-fluent");
}

#[test]
fn hiding_and_shadowing_are_warnings() {
    let text = "library Foo\ndefine X: 1\ndefine function F(X Integer): X\n\
                define function Abs(d Decimal): d\ndefine A: Abs(1)\ndefine B: F(X)";
    let compilation = compile_with(Options::default(), text);
    assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
    let operand = at(text, "X", 1);
    let call = at(text, "Abs", 1);
    assert_eq!(
        found(&compilation),
        [
            (Code::HidesName, operand.0, operand.1),
            (Code::ShadowsSystem, call.0, call.1),
        ]
    );
    assert!(
        compilation
            .diagnostics
            .iter()
            .all(|d| d.severity == Severity::Warning)
    );
    let library = json(&Compilation {
        diagnostics: Vec::new(),
        ..compilation
    });
    let defs = &library["library"]["statements"]["def"];
    assert_eq!(defs[1]["expression"]["type"], "OperandRef");
    assert_eq!(defs[3]["expression"]["type"], "FunctionRef");
}

#[test]
fn a_long_function_cycle_is_a_diagnostic_on_a_small_stack() {
    let mut text = "library Chain\ndefine function F0(): F1999()\n".to_owned();
    for i in 1..2000 {
        writeln!(text, "define function F{i}(): F{}()", i - 1).unwrap();
    }
    let compilation = on_small_stack(move || compile_with(Options::default(), &text));
    assert!(compilation.elm.is_none());
    assert_eq!(
        compilation.diagnostics.len(),
        1,
        "{:?}",
        compilation.diagnostics
    );
}

/// A Resolver over named in-memory Libraries, `<Name>` or `<Name>-<version>`, that counts its
/// lookups.
#[cfg(test)]
struct Libraries {
    sources: Vec<(&'static str, &'static str)>,
    lookups: std::cell::Cell<usize>,
}

#[cfg(test)]
impl Libraries {
    fn new(sources: &[(&'static str, &'static str)]) -> Self {
        Self {
            sources: sources.to_vec(),
            lookups: std::cell::Cell::new(0),
        }
    }
}

#[cfg(test)]
impl elmforge::Resolver for Libraries {
    fn model_info(&self, _request: &elmforge::ModelInfoRequest<'_>) -> Option<Source> {
        None
    }

    fn library(&self, request: &elmforge::LibraryRequest<'_>) -> Option<Source> {
        self.lookups.set(self.lookups.get() + 1);
        let versioned = request.version.map(|v| format!("{}-{v}", request.name));
        let names = versioned.into_iter().chain([request.name.to_owned()]);
        names.into_iter().find_map(|name| {
            let (id, text) = self.sources.iter().find(|(id, _)| *id == name)?;
            Some(Source::new(format!("{id}.cql"), *text))
        })
    }
}

#[cfg(test)]
fn compile_root(text: &str, libraries: &Libraries, cache: &Cache) -> Compilation {
    compile(&Source::new("Root.cql", text), libraries, cache)
}

#[cfg(test)]
fn found_in(compilation: &Compilation) -> Vec<(&str, Code, u32, u32)> {
    compilation
        .diagnostics
        .iter()
        .map(|d| (d.span.source.as_str(), d.code, d.span.start, d.span.end))
        .collect()
}

#[test]
fn qualified_references_reach_public_members_of_an_included_library() {
    let libraries = Libraries::new(&[(
        "Lib-1",
        "library Lib version '1'\ncodesystem CS: 'urn:cs'\nparameter P Integer default 1\n\
         define X: 2\ndefine function F(i Integer): i\ndefine fluent function g(i Integer): i",
    )]);
    let text = "library Root\ninclude Lib version '1' called L\ncode C: 'c' from L.CS\n\
                define A: L.X + L.P\ndefine B: L.F(1)\ndefine D: 1.g()\ndefine E: L.CS";
    let compilation = compile_root(text, &libraries, &Cache::default());
    let library = json(&compilation);
    let library = &library["library"];
    assert_eq!(library["includes"]["def"][0]["localIdentifier"], "L");
    assert_eq!(library["codes"]["def"][0]["codeSystem"]["libraryName"], "L");
    let defs = &library["statements"]["def"];
    let add = &defs[0]["expression"]["operand"];
    assert_eq!(add[0]["type"], "ExpressionRef");
    assert_eq!(add[0]["libraryName"], "L");
    assert_eq!(add[1]["type"], "ParameterRef");
    assert_eq!(defs[1]["expression"]["libraryName"], "L");
    // An unqualified fluent call falls back to the include's fluent functions.
    assert_eq!(defs[2]["expression"]["name"], "g");
    assert_eq!(defs[2]["expression"]["libraryName"], "L");
    assert_eq!(defs[3]["expression"]["type"], "CodeSystemRef");
}

#[test]
fn include_errors_have_stable_codes_and_spans() {
    let libraries = Libraries::new(&[
        (
            "Lib",
            "library Lib\ndefine private Hidden: 1\ndefine private function H(): 1",
        ),
        ("V", "library V version '3'"),
        ("Plain", "library Plain"),
        ("Renamed", "library Other"),
    ]);
    let cases: [(&str, &str, usize, Code); 7] = [
        (
            "include Lib\ndefine A: Lib.Hidden",
            "Hidden",
            0,
            Code::PrivateAccess,
        ),
        (
            "include Lib\ndefine A: Lib.H()",
            "H()",
            0,
            Code::PrivateAccess,
        ),
        ("include Lib\ndefine A: Lib", "Lib", 1, Code::LibraryAsValue),
        ("include Gone", "include Gone", 0, Code::LibraryNotFound),
        (
            "include V version '4'",
            "include V version '4'",
            0,
            Code::LibraryVersionMismatch,
        ),
        (
            "include Plain version '1'",
            "include Plain version '1'",
            0,
            Code::LibraryVersionMismatch,
        ),
        (
            "include Renamed",
            "include Renamed",
            0,
            Code::LibraryNameMismatch,
        ),
    ];
    for (body, needle, nth, code) in cases {
        let text = format!("library Root\n{body}");
        let compilation = compile_root(&text, &libraries, &Cache::default());
        let (start, mut end) = at(&text, needle, nth);
        if needle == "H()" {
            end -= 2;
        }
        assert_eq!(
            found_in(&compilation),
            [("Root.cql", code, start, end)],
            "{body}"
        );
    }
    assert_eq!(Code::PrivateAccess.as_str(), "name/private");
    assert_eq!(Code::IncludeCycle.as_str(), "library/include-cycle");
}

#[test]
fn an_include_cycle_is_reported_at_the_include_that_closes_it() {
    let libraries = Libraries::new(&[
        ("A", "library A\ninclude B\ndefine X: 1"),
        ("B", "library B\ninclude C"),
        ("C", "library C\ninclude A"),
    ]);
    let text = "library A\ninclude B\ndefine X: 1";
    let compilation = compile_root(text, &libraries, &Cache::default());
    let closing = "library C\ninclude A";
    let (start, end) = at(closing, "include A", 0);
    assert_eq!(
        found_in(&compilation),
        [("C.cql", Code::IncludeCycle, start, end)]
    );
    let labels: Vec<&str> = compilation.diagnostics[0]
        .labels
        .iter()
        .map(|label| label.span.source.as_str())
        .collect();
    assert_eq!(labels, ["Root.cql", "B.cql"]);

    let selfish = compile_root("library S\ninclude S", &libraries, &Cache::default());
    assert_eq!(
        found_in(&selfish),
        [("Root.cql", Code::IncludeCycle, 10, 19)]
    );
}

#[test]
fn an_included_librarys_errors_fail_the_root_and_are_reported_again_from_the_cache() {
    let broken = "library Broken\ndefine Bad: 1 + 'a'\ndefine Good: 2";
    let libraries = Libraries::new(&[("Broken", broken)]);
    let cache = Cache::default();
    let text = "library Root\ninclude Broken\ndefine A: Broken.Good\ndefine B: Broken.Bad";
    let (start, end) = at(broken, "1 + 'a'", 0);
    let expected = [("Broken.cql", Code::NoMatchingOverload, start, end)];
    let first = compile_root(text, &libraries, &cache);
    assert!(first.elm.is_none());
    // `Broken.Bad` failed in its own Library, so the reference to it is silent.
    assert_eq!(found_in(&first), expected);
    let second = compile_root(text, &libraries, &cache);
    assert_eq!(found_in(&second), expected);
    // The second compile found Broken in the cache.
    assert_eq!(libraries.lookups.get(), 1);
}

#[test]
fn a_diamond_include_checks_the_shared_library_once() {
    let libraries = Libraries::new(&[
        ("Left", "library Left\ninclude Base\ndefine L: Base.X"),
        ("Right", "library Right\ninclude Base\ndefine R: Base.X"),
        ("Base", "library Base\ndefine X: 1"),
    ]);
    let text = "library Root\ninclude Left\ninclude Right\ndefine A: Left.L + Right.R";
    let compilation = compile_root(text, &libraries, &Cache::default());
    assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
    assert_eq!(libraries.lookups.get(), 3);
}

#[test]
fn ampersand_converts_each_operand_to_string_before_coalescing() {
    // The same shape whichever operand is null, so it never depends on what came before.
    for (text, null_operand) in [("null & 'a'", 0), ("'a' & null", 1)] {
        let source = format!("library Foo\ndefine A: {text}");
        let library = &json(&compile_with(Options::default(), &source))["library"];
        let concatenate = &library["statements"]["def"][0]["expression"];
        assert_eq!(concatenate["type"], "Concatenate", "{text}");
        let coalesce = &concatenate["operand"][null_operand];
        assert_eq!(coalesce["type"], "Coalesce", "{text}");
        assert_eq!(coalesce["operand"][0]["type"], "As", "{text}");
        assert_eq!(coalesce["operand"][0]["operand"]["type"], "Null", "{text}");
        assert_eq!(coalesce["operand"][1]["value"], "", "{text}");
        assert_eq!(
            coalesce["resultTypeName"], "{urn:hl7-org:elm-types:r1}String",
            "{text}"
        );
    }
}

#[test]
fn string_addition_is_concatenate_without_a_signature() {
    let library = &json(&compile_with(
        Options::default(),
        "library Foo\ndefine A: 'a' + 'b'",
    ))["library"];
    let expression = &library["statements"]["def"][0]["expression"];
    assert_eq!(expression["type"], "Concatenate");
    assert_eq!(expression["signature"], serde_json::json!([]));
}

#[test]
fn a_mistyped_ampersand_operand_is_a_located_mismatch() {
    let text = "library Foo\ndefine A: 'a' & 1";
    let compilation = compile_with(Options::default(), text);
    let (start, end) = at(text, "1", 0);
    assert_eq!(found(&compilation), [(Code::TypeMismatch, start, end)]);
}

#[test]
fn a_long_literal_outside_64_bits_is_an_error() {
    for literal in [
        "9223372036854775808L",
        "+9223372036854775808L",
        "-9223372036854775809L",
        "-(9223372036854775808L)",
        "99999999999999999999999999999999999999999L",
    ] {
        let text = format!("library Foo\ndefine A: {literal}\ndefine B: 1L");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_none(), "{literal}");
        let token = literal
            .trim_start_matches(['+', '-', '('])
            .trim_end_matches(')');
        let (start, end) = at(&text, token, 0);
        assert_eq!(
            found(&compilation),
            [(Code::LiteralOutOfRange, start, end)],
            "{literal}"
        );
    }
}

#[test]
fn the_most_negative_long_is_a_negated_literal() {
    let text = "library Foo\ndefine A: -9223372036854775808L";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let negate = &library["statements"]["def"][0]["expression"];
    assert_eq!(negate["type"], "Negate");
    assert_eq!(negate["operand"]["value"], "9223372036854775808");
    assert_eq!(
        negate["operand"]["valueType"],
        "{urn:hl7-org:elm-types:r1}Long"
    );
}

#[test]
fn a_decimal_beyond_the_required_range_compiles_with_a_warning() {
    for literal in [
        "0.000000001",
        "10000000000000000000000000000.00000000",
        "123456789012345678901234567.89",
    ] {
        let text = format!("library Foo\ndefine A: -{literal}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_some(), "{literal}");
        let (start, end) = at(&text, literal, 0);
        assert_eq!(
            found(&compilation),
            [(Code::LiteralBeyondRequiredRange, start, end)],
            "{literal}"
        );
        assert_eq!(compilation.diagnostics[0].severity, Severity::Warning);
        let json = to_json(compilation.elm.as_ref().unwrap());
        assert!(json.contains(&format!("\"value\":\"{literal}\"")), "{json}");
    }
    for literal in ["0.00000001", "00012345678901234567890.12345678", "1.0"] {
        let text = format!("library Foo\ndefine A: {literal}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.diagnostics.is_empty(), "{literal}");
    }
}

#[test]
fn casts_and_conversions_report_unrelated_types_at_the_expression() {
    for (expression, code) in [
        ("'a' as Integer", Code::TypeMismatch),
        ("cast 1 as List<Integer>", Code::TypeMismatch),
        ("convert true to Date", Code::TypeMismatch),
        ("convert 1 to Nope", Code::UnresolvedName),
    ] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        let (start, end) = if code == Code::UnresolvedName {
            at(&text, "Nope", 0)
        } else {
            at(&text, expression, 0)
        };
        assert_eq!(found(&compilation), [(code, start, end)], "{expression}");
    }
}

#[test]
fn convert_to_the_operand_type_adds_no_node() {
    let library = &json(&compile_with(
        Options::default(),
        "library Foo\ndefine A: convert 5 to Integer\ndefine B: cast null as Integer",
    ))["library"];
    let defs = &library["statements"]["def"];
    assert_eq!(defs[0]["expression"]["type"], "Literal");
    assert_eq!(defs[1]["expression"]["type"], "As");
    assert_eq!(defs[1]["expression"]["strict"], true);
}

#[test]
fn an_invalid_unit_is_an_error_on_the_unit() {
    for (expression, unit) in [
        ("5 'foo'", "'foo'"),
        ("5 ' mg'", "' mg'"),
        ("5 'k[in_i]'", "'k[in_i]'"),
        ("5 '{}'", "'{}'"),
        ("1 'Year'", "'Year'"),
        ("1 'mg':2 'Cel/h'", "'Cel/h'"),
        ("convert 1 'g' to '10^3'", "'10^3'"),
    ] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_none(), "{expression}");
        let (start, end) = at(&text, unit, 0);
        assert_eq!(
            found(&compilation),
            [(Code::UnitInvalid, start, end)],
            "{expression}"
        );
    }
}

#[test]
fn an_arbitrary_unit_warns_on_the_literal() {
    for expression in ["10 '[IU]'", "1 'k[IU]/mL'", "1:2 '[arb\\'U]'"] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_some(), "{expression}");
        let (start, end) = at(&text, expression, 0);
        assert_eq!(
            found(&compilation),
            [(Code::UnitArbitrary, start, end)],
            "{expression}"
        );
        assert_eq!(compilation.diagnostics[0].severity, Severity::Warning);
    }
}

#[test]
fn calendar_keywords_and_strings_skip_ucum() {
    let text = "library Foo\ndefine A: 1 'years' + 2 weeks\n\
                define B: ToQuantity('5 \\'foo\\'')\ndefine C: convert 3 days to 'weeks'";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    assert_eq!(defs[0]["expression"]["operand"][0]["unit"], "years");
    assert_eq!(defs[0]["expression"]["operand"][1]["unit"], "weeks");
    let convert = &defs[2]["expression"];
    assert_eq!(convert["type"], "ConvertQuantity");
    assert_eq!(convert["operand"][0]["unit"], "days");
    assert_eq!(convert["operand"][1]["value"], "wk");
}

#[test]
fn quantity_values_are_canonical_decimals_with_their_literal_check() {
    let text = "library Foo\ndefine A: 007.50 'mg'\ndefine B: 1:0.000000001";
    let compilation = compile_with(Options::default(), text);
    let (start, end) = at(text, "0.000000001", 0);
    assert_eq!(
        found(&compilation),
        [(Code::LiteralBeyondRequiredRange, start, end)]
    );
    let json = to_json(compilation.elm.as_ref().unwrap());
    assert!(json.contains(r#""value":7.50,"unit":"mg""#), "{json}");
    assert!(json.contains(r#""value":0.000000001,"unit":"1""#), "{json}");
}

#[test]
fn a_temporal_component_out_of_range_is_an_error_on_the_component() {
    for (literal, component, nth) in [
        ("@2020-00-01", "00", 0),
        ("@2020-13", "13", 0),
        ("@2020-01-00", "00", 0),
        ("@2014-02-29", "29", 0),
        ("@2014-04-31", "31", 0),
        ("@2020-01-01T24:00:00", "24", 0),
        ("@2020-01-01T10:60", "60", 0),
        ("@2020-01-01T10:00:60", "60", 0),
        ("@T24", "24", 0),
        ("@T24:00:00", "24", 0),
        ("@T23:60", "60", 0),
        ("@T23:59:60.999", "60", 0),
    ] {
        let text = format!("library Foo\ndefine A: {literal}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_none(), "{literal}");
        let offset = text.find(literal).unwrap();
        let (start, end) = at(&text[offset..], component, nth);
        let offset = u32::try_from(offset).unwrap();
        assert_eq!(
            found(&compilation),
            [(Code::LiteralOutOfRange, offset + start, offset + end)],
            "{literal}"
        );
    }
}

#[test]
fn a_timezone_offset_out_of_range_is_an_error_on_the_offset() {
    for (literal, span) in [
        ("@2020-01-01T00:00-14:00", "-14:00"),
        ("@2020-01-01T00:00-13:01", "-13:01"),
        ("@2020-01-01T00:00+14:30", "+14:30"),
        ("@2020-01-01T00:00+15:00", "+15:00"),
        ("@2020-01-01T00:00+05:60", "60"),
    ] {
        let text = format!("library Foo\ndefine A: {literal}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_none(), "{literal}");
        let (start, end) = at(&text, span, 0);
        assert_eq!(
            found(&compilation),
            [(Code::LiteralOutOfRange, start, end)],
            "{literal}"
        );
    }
}

#[test]
fn year_zero_and_long_fractions_compile_with_warnings() {
    let text = "library Foo\ndefine A: @0000-01-01\ndefine B: @2014-01-01T00:00:00.12345\n\
                define C: @T10:00:00.9999";
    let compilation = compile_with(Options::default(), text);
    let year = at(text, "0000", 0);
    let fraction = at(text, "12345", 0);
    let time = at(text, "9999", 0);
    assert_eq!(
        found(&compilation),
        [
            (Code::LiteralBeyondRequiredRange, year.0, year.1),
            (Code::LiteralPrecisionTruncated, fraction.0, fraction.1),
            (Code::LiteralPrecisionTruncated, time.0, time.1),
        ]
    );
    assert!(
        compilation
            .diagnostics
            .iter()
            .all(|d| d.severity == Severity::Warning)
    );
    let elm: serde_json::Value =
        serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    let defs = &elm["library"]["statements"]["def"];
    assert_eq!(defs[0]["expression"]["year"]["value"], "0");
    assert_eq!(defs[1]["expression"]["millisecond"]["value"], "123");
    assert_eq!(defs[2]["expression"]["millisecond"]["value"], "999");
}

#[test]
fn temporal_literals_lower_to_selectors() {
    let text = "library Foo\ndefine A: @2014-02\ndefine B: @2014TZ\n\
                define C: @2014-02-03T04:05:06.7-05:30\ndefine D: @T04:05";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    let date = &defs[0]["expression"];
    assert_eq!(
        (&date["type"], &date["month"]["value"]),
        (&"Date".into(), &"2".into())
    );
    assert!(date.get("day").is_none());
    let utc = &defs[1]["expression"];
    assert_eq!(utc["type"], "DateTime");
    assert!(utc.get("month").is_none());
    assert_eq!(utc["timezoneOffset"]["value"], "0");
    let full = &defs[2]["expression"];
    assert_eq!(full["millisecond"]["value"], "700");
    assert_eq!(full["timezoneOffset"]["value"], "-5.5");
    assert_eq!(
        full["timezoneOffset"]["valueType"],
        "{urn:hl7-org:elm-types:r1}Decimal"
    );
    let time = &defs[3]["expression"];
    assert_eq!(
        (&time["type"], &time["minute"]["value"]),
        (&"Time".into(), &"5".into())
    );
}

#[test]
fn week_from_is_an_error_on_the_component() {
    let text = "library Foo\ndefine A: week from @2014-01-01";
    let compilation = compile_with(Options::default(), text);
    assert!(compilation.elm.is_none());
    let (start, end) = at(text, "week", 0);
    assert_eq!(found(&compilation), [(Code::TypeMismatch, start, end)]);
}

#[test]
fn component_from_sets_the_precision() {
    let text = "library Foo\ndefine A: hour from @T04:05\ndefine B: date from @2014-01-01T00";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    assert_eq!(defs[0]["expression"]["type"], "DateTimeComponentFrom");
    assert_eq!(defs[0]["expression"]["precision"], "Hour");
    assert_eq!(defs[1]["expression"]["type"], "DateFrom");
    assert!(defs[1]["expression"].get("precision").is_none());
}

#[test]
fn duration_and_difference_between_set_the_precision() {
    let text = "library Foo\ndefine A: days between @2014 and @2015\n\
                define B: difference in weeks between @T10 and @T11 = 0";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    assert_eq!(defs[0]["expression"]["type"], "DurationBetween");
    assert_eq!(defs[0]["expression"]["precision"], "Day");
    let difference = &defs[1]["expression"]["operand"][0];
    assert_eq!(difference["type"], "DifferenceBetween");
    assert_eq!(difference["precision"], "Week");
}

#[test]
fn week_precision_comparisons_are_errors_on_the_precision() {
    for expression in [
        "@2014-01-01 same week as @2014-01-02",
        "@2014-01-01 before week of @2014-01-02",
        "@2014-01-01 same week or after @2014-01-02",
    ] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_none(), "{expression}");
        let (start, end) = at(&text, "week", 0);
        assert_eq!(
            found(&compilation),
            [(Code::TypeMismatch, start, end)],
            "{expression}"
        );
    }
}

#[test]
fn interval_timing_phrases_are_unsupported() {
    for (expression, part) in [
        ("@2014 starts before @2015", "starts"),
        ("@2014 ends same day as @2015", "ends"),
        ("@2014 before start @2015", "start"),
        ("@2014 3 days or less before @2015", "or less"),
        ("@2014 less than 3 days after @2015", "less than"),
    ] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        let (start, end) = at(&text, part, 0);
        assert_eq!(
            found(&compilation),
            [(Code::Unsupported, start, end)],
            "{expression}"
        );
    }
}

#[test]
fn timing_phrases_lower_like_the_translator() {
    let text = "library Foo\ndefine A: @2014 same month or before @2015\n\
                define B: @2014 on or after day of @2015\n\
                define C: @2014 3 days before @2015\n\
                define D: @2014 more than 1 year after @2015";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    let a = &defs[0]["expression"];
    assert_eq!(
        (&a["type"], &a["precision"]),
        (&"SameOrBefore".into(), &"Month".into())
    );
    let b = &defs[1]["expression"];
    assert_eq!(
        (&b["type"], &b["precision"]),
        (&"SameOrAfter".into(), &"Day".into())
    );
    let c = &defs[2]["expression"];
    assert_eq!(c["type"], "SameAs");
    assert_eq!(c["operand"][1]["type"], "Subtract");
    assert_eq!(c["operand"][1]["operand"][1]["unit"], "days");
    let d = &defs[3]["expression"];
    assert_eq!(d["type"], "After");
    assert_eq!(d["operand"][1]["type"], "Add");
}

#[test]
fn list_promotion_and_demotion_are_never_applied() {
    for expression in ["Sum(1)", "Abs({ 1 })", "First(1)", "{ 1 } + 1"] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, [Code::NoMatchingOverload], "{expression}");
    }
}

#[test]
fn a_declared_element_type_converts_or_rejects_each_element() {
    let text = "library Foo\ndefine A: List<Integer> { 1, 2.5 }";
    let compilation = compile_with(Options::default(), text);
    let (start, end) = at(text, "2.5", 0);
    assert_eq!(found(&compilation), [(Code::TypeMismatch, start, end)]);

    let text = "library Foo\ndefine A: List<Decimal> { 1, null }";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let list = &library["statements"]["def"][0]["expression"];
    assert!(list.get("typeSpecifier").is_none(), "{list}");
    assert_eq!(
        list["resultTypeSpecifier"]["elementType"]["name"],
        "{urn:hl7-org:elm-types:r1}Decimal"
    );
    assert_eq!(list["element"][0]["type"], "ToDecimal");
    assert_eq!(list["element"][1]["type"], "As");
}

#[test]
fn set_operators_over_unrelated_lists_are_unsupported() {
    // Their result is a list of a Choice (ADR 0008), which Elmforge cannot compile yet.
    for expression in [
        "{ 1 } union { 'a' }",
        "{ 1 } | { 2.0 }",
        "{ 1 } except { { 1 } }",
    ] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        let (start, end) = at(&text, expression, 0);
        assert_eq!(
            found(&compilation),
            [(Code::Unsupported, start, end)],
            "{expression}"
        );
    }
    // A list of a subtype, or `null`, needs no Choice.
    for expression in ["{ 1 } union { }", "{ 1 } intersect null"] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
    }
}

#[test]
fn includes_and_membership_at_a_precision_are_unsupported() {
    for (expression, part) in [
        ("{ @2014 } includes day of @2014", "day"),
        ("@2014 during day of { @2014 }", "day"),
        ("@2014 in day of { @2014 }", "day"),
        ("{ @2014 } starts during { @2014 }", "starts"),
    ] {
        let text = format!("library Foo\ndefine A: {expression}");
        let compilation = compile_with(Options::default(), &text);
        let (start, end) = at(&text, part, 0);
        assert_eq!(
            found(&compilation),
            [(Code::Unsupported, start, end)],
            "{expression}"
        );
    }
}

#[test]
fn includes_takes_the_cheaper_of_the_list_and_point_forms() {
    let text = "library Foo\ndefine A: { 1 } includes { 1 }\ndefine B: { 1 } includes 1\n\
                define C: { { 1 } } includes { 1 }\ndefine D: 1 properly included in { 1.0 }";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    let types: Vec<_> = (0..4)
        .map(|i| defs[i]["expression"]["type"].clone())
        .collect();
    assert_eq!(types, ["Includes", "Contains", "Contains", "ProperIn"]);
    assert_eq!(defs[3]["expression"]["operand"][0]["type"], "ToDecimal");
}

#[test]
fn a_list_converts_element_by_element_in_a_query() {
    let text = "library Foo\ndefine A: Avg({ 1, 2 })";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let query = &library["statements"]["def"][0]["expression"]["source"];
    assert_eq!(query["type"], "Query");
    assert!(query.get("locator").is_none(), "{query}");
    assert_eq!(query["source"][0]["alias"], "X");
    assert_eq!(query["source"][0]["expression"]["type"], "List");
    let element = &query["return"]["expression"];
    assert_eq!(element["type"], "ToDecimal");
    assert_eq!(element["operand"]["type"], "AliasRef");
    assert_eq!(element["operand"]["name"], "X");
}

#[test]
fn skip_take_and_tail_are_slices() {
    let text = "library Foo\ndefine A: Skip({ 1 }, 1)\ndefine B: Take({ 1 }, null as Integer)\n\
                define C: Tail({ 1 })";
    let library = &json(&compile_with(Options::default(), text))["library"];
    let defs = &library["statements"]["def"];
    let skip = &defs[0]["expression"];
    assert_eq!(skip["type"], "Slice");
    assert_eq!(skip["startIndex"]["value"], "1");
    assert_eq!(skip["endIndex"]["type"], "Null");
    let take = &defs[1]["expression"];
    assert_eq!(take["startIndex"]["value"], "0");
    assert_eq!(take["endIndex"]["type"], "Coalesce");
    assert_eq!(take["endIndex"]["operand"][0]["type"], "As");
    assert_eq!(take["endIndex"]["operand"][1]["value"], "0");
    let tail = &defs[2]["expression"];
    assert_eq!(tail["startIndex"]["value"], "1");
    assert_eq!(tail["endIndex"]["type"], "Null");
    assert_eq!(tail["signature"].as_array().map(Vec::len), Some(1));
}
