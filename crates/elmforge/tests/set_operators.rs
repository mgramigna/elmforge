//! CQL 2.0 set operator modifiers (ADR 0010). Expectations follow the 2.0 publication; the
//! pinned Reference Translator has no 2.0 grammar, so they are written independently.
//! - `union`, `|`, `intersect`, and `except` take `all` or `all ordered` before the right operand
//!   (grammar `inFixSetExpression`). The list `Union`, `Intersect`, and `Except` carry them as the
//!   `all` and `ordered` attributes, absent by default, and `ordered` only with `all`
//!   (spec: 04-logicalspecification#union, #intersect, #except; 09-b-cqlreference#union-1).
//! - `X.combine(Y, true)` is `X union all ordered Y`; `X.combine(Y)` keeps its 1.5 translation,
//!   `Flatten({ X, Y })` (spec: 16-i-fhirpathtranslation#combine).
//!
//! Duplicate and order behavior is the engine's; these tests check that the ELM asks for it.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, EmptyResolver, LanguageVersion, LibraryRequest, ModelInfoRequest,
    Options, Resolver, Severity, Source, compile, to_json,
};
use serde_json::Value;

const VERSIONS: [LanguageVersion; 2] = [LanguageVersion::V1_5, LanguageVersion::V2_0];

const ANY: &str = "{urn:hl7-org:elm-types:r1}Any";
const DECIMAL: &str = "{urn:hl7-org:elm-types:r1}Decimal";
const INTEGER: &str = "{urn:hl7-org:elm-types:r1}Integer";
const STRING: &str = "{urn:hl7-org:elm-types:r1}String";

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

/// The expression of each statement, by name.
fn expression<'a>(defs: &'a [Value], name: &str) -> &'a Value {
    &defs.iter().find(|def| def["name"] == name).unwrap()["expression"]
}

/// The element type name of a list type specifier.
fn element_of(specifier: &Value) -> &str {
    assert_eq!(specifier["type"], "ListTypeSpecifier", "{specifier}");
    specifier["elementType"]["name"].as_str().unwrap()
}

/// The `(all, ordered)` attributes of a set operator node of type `ty`, and its two operands.
fn set_node<'a>(node: &'a Value, ty: &str) -> ((Option<bool>, Option<bool>), [&'a Value; 2]) {
    assert_eq!(node["type"], ty, "{node}");
    let operands = node["operand"].as_array().unwrap();
    assert_eq!(operands.len(), 2, "{node}");
    let flag = |key: &str| node.get(key).map(|v| v.as_bool().unwrap());
    ((flag("all"), flag("ordered")), [&operands[0], &operands[1]])
}

/// The Integer values of a list literal, in order; a `Null` element is `None`.
fn integers(list: &Value) -> Vec<Option<i64>> {
    assert_eq!(list["type"], "List", "{list}");
    list["element"]
        .as_array()
        .unwrap()
        .iter()
        .map(|element| {
            if element["type"] == "Literal" {
                return Some(element["value"].as_str().unwrap().parse().unwrap());
            }
            assert!(
                element["type"] == "As" || element["type"] == "Null",
                "{element}"
            );
            None
        })
        .collect()
}

const KEEP: (Option<bool>, Option<bool>) = (Some(true), None);
const KEEP_ORDER: (Option<bool>, Option<bool>) = (Some(true), Some(true));
const DEFAULT: (Option<bool>, Option<bool>) = (None, None);

#[test]
fn modifiers_set_all_and_ordered_on_each_list_operator() {
    // The Appendix B examples, each with the modifier its name gives.
    let text = "library Test\n\
                define UnionAll: { 1, 2, 3, 3 } union all { 5, 4, 4 }\n\
                define UnionAllOrdered: { 1, 2, 3, 3 } union all ordered { 5, 4, 4 }\n\
                define PipeAll: { 1, 2, 3, 3 } | all { 5, 4, 4 }\n\
                define PipeAllOrdered: { 1, 2, 3, 3 } | all ordered { 5, 4, 4 }\n\
                define IntersectAll: { 1, 3, 3, 5 } intersect all { 3, 5, 7 }\n\
                define IntersectAllOrdered: { 5, 3, 3, 1 } intersect all ordered { 3, 5, 7 }\n\
                define ExceptAll: { 1, 3, 3, 5, 7 } except all { 1, 3 }\n\
                define ExceptAllOrdered: { 7, 5, 3, 3, 1 } except all ordered { 1, 3 }";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let cases: [(&str, &str, _, &[i64], &[i64]); 8] = [
        ("UnionAll", "Union", KEEP, &[1, 2, 3, 3], &[5, 4, 4]),
        (
            "UnionAllOrdered",
            "Union",
            KEEP_ORDER,
            &[1, 2, 3, 3],
            &[5, 4, 4],
        ),
        ("PipeAll", "Union", KEEP, &[1, 2, 3, 3], &[5, 4, 4]),
        (
            "PipeAllOrdered",
            "Union",
            KEEP_ORDER,
            &[1, 2, 3, 3],
            &[5, 4, 4],
        ),
        ("IntersectAll", "Intersect", KEEP, &[1, 3, 3, 5], &[3, 5, 7]),
        (
            "IntersectAllOrdered",
            "Intersect",
            KEEP_ORDER,
            &[5, 3, 3, 1],
            &[3, 5, 7],
        ),
        ("ExceptAll", "Except", KEEP, &[1, 3, 3, 5, 7], &[1, 3]),
        (
            "ExceptAllOrdered",
            "Except",
            KEEP_ORDER,
            &[7, 5, 3, 3, 1],
            &[1, 3],
        ),
    ];
    for (name, ty, flags, left, right) in cases {
        let node = expression(&defs, name);
        let (found, [l, r]) = set_node(node, ty);
        assert_eq!(found, flags, "{name}");
        // Duplicates and operand order reach the ELM as written.
        let some = |values: &[i64]| values.iter().copied().map(Some).collect::<Vec<_>>();
        assert_eq!(integers(l), some(left), "{name}");
        assert_eq!(integers(r), some(right), "{name}");
        assert_eq!(element_of(&node["resultTypeSpecifier"]), INTEGER, "{name}");
        let signature = node["signature"].as_array().unwrap();
        assert_eq!(signature.len(), 2, "{name}");
        for param in signature {
            assert_eq!(element_of(param), INTEGER, "{name}");
        }
    }
}

#[test]
fn unmodified_operators_keep_their_one_point_five_elm_under_both_versions() {
    let text = "library Test\n\
                define U: { 1, 2, 3, 3 } union { 5, 4, 4 }\n\
                define P: { 1, 2, 3, 3 } | { 5, 4, 4 }\n\
                define I: { 1, 3, 3, 5 } intersect { 3, 5, 7 }\n\
                define E: { 1, 3, 3, 5, 7 } except { 1, 3 }\n\
                define Chain: { 1 } union { 2 } union { 3 } union { 4 }\n\
                define Mixed: { 1, 2 } union { 1.5 }\n\
                define Intervals: Interval[1, 3] union Interval[2, 5]\n\
                define Nulls: null union null";
    let older = clean(&compile_in(LanguageVersion::V1_5, text));
    let newer = clean(&compile_in(LanguageVersion::V2_0, text));
    assert_eq!(older, newer);
    for def in &newer {
        let node = &def["expression"];
        for key in ["all", "ordered"] {
            assert!(node.get(key).is_none(), "{key} {node}");
        }
    }
    // The translator's pairing of a chain is unchanged: `(a union b) union (c union d)`.
    let (_, [left, right]) = set_node(expression(&newer, "Chain"), "Union");
    let (flags, [a, b]) = set_node(left, "Union");
    assert_eq!(flags, DEFAULT);
    assert_eq!((integers(a), integers(b)), (vec![Some(1)], vec![Some(2)]));
    let (_, [c, d]) = set_node(right, "Union");
    assert_eq!((integers(c), integers(d)), (vec![Some(3)], vec![Some(4)]));
    // Two untyped nulls stay the interval overload without a modifier.
    let nulls = expression(&newer, "Nulls");
    assert_eq!(
        nulls["resultTypeSpecifier"]["type"],
        "IntervalTypeSpecifier"
    );
}

#[test]
fn modified_chains_keep_their_source_grouping_and_order() {
    let text = "library Test\n\
                define A: { 1 } union all { 2 } union all { 3 } union all { 4 }\n\
                define B: { 1 } union all ordered ({ 2 } union all ordered { 3 })\n\
                define C: { 1 } union { 2 } union all { 3 }\n\
                define D: ({ 1 } union all { 2 }) union { 3 } union { 4 }\n\
                define E: { 1, 1 } intersect all ordered { 1 } except all { 1 }\n\
                define F: distinct ({ 1 } union all { 1 })";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let one = |value| vec![Some(value)];

    // Left-nested as written, with no pairing of the third and fourth operands.
    let (flags, [first_three, fourth]) = set_node(expression(&defs, "A"), "Union");
    assert_eq!((flags, integers(fourth)), (KEEP, one(4)));
    let (flags, [first_two, third]) = set_node(first_three, "Union");
    assert_eq!((flags, integers(third)), (KEEP, one(3)));
    let (flags, [first, second]) = set_node(first_two, "Union");
    assert_eq!(
        (flags, integers(first), integers(second)),
        (KEEP, one(1), one(2))
    );

    // A parenthesized right operand stays on the right.
    let (flags, [first, last_two]) = set_node(expression(&defs, "B"), "Union");
    assert_eq!((flags, integers(first)), (KEEP_ORDER, one(1)));
    let (flags, [second, third]) = set_node(last_two, "Union");
    assert_eq!(
        (flags, integers(second), integers(third)),
        (KEEP_ORDER, one(2), one(3))
    );

    // An unmodified operator inside keeps its default.
    let (flags, [first_two, third]) = set_node(expression(&defs, "C"), "Union");
    assert_eq!((flags, integers(third)), (KEEP, one(3)));
    assert_eq!(set_node(first_two, "Union").0, DEFAULT);

    // An unmodified chain does not pair into a modified operand.
    let (flags, [left, four]) = set_node(expression(&defs, "D"), "Union");
    assert_eq!((flags, integers(four)), (DEFAULT, one(4)));
    let (flags, [inner, three]) = set_node(left, "Union");
    assert_eq!((flags, integers(three)), (DEFAULT, one(3)));
    assert_eq!(set_node(inner, "Union").0, KEEP);

    // Set operators share one precedence and associate to the left.
    let (flags, [left, right]) = set_node(expression(&defs, "E"), "Except");
    assert_eq!((flags, integers(right)), (KEEP, one(1)));
    let (flags, [kept, against]) = set_node(left, "Intersect");
    assert_eq!(
        (flags, integers(kept), integers(against)),
        (KEEP_ORDER, vec![Some(1), Some(1)], one(1))
    );

    let distinct = expression(&defs, "F");
    assert_eq!(distinct["type"], "Distinct");
    assert_eq!(set_node(&distinct["operand"], "Union").0, KEEP);
}

#[test]
fn modified_operands_take_the_same_conversions_as_unmodified_ones() {
    // Each pair compiles to the same ELM with and without `all ordered`, but for the attributes.
    let pairs = [
        "{ 1, 2 } OP { 1.5 }",
        "{ 1 } OP { 'a' }",
        "null OP { 2 }",
        "{ 1 } OP null",
        "{ 1, null } OP { null }",
        "{ 1 } OP { 2L }",
        "List<Integer>{} OP List<Decimal>{ 1.0 }",
    ];
    for op in ["union", "|", "intersect", "except"] {
        let library = |op: &str| {
            let defines: Vec<String> = pairs
                .iter()
                .enumerate()
                .map(|(i, pair)| format!("define D{i}: {}", pair.replace("OP", op)))
                .collect();
            format!("library Test\n{}", defines.join("\n"))
        };
        let (plain, modified) = (library(op), library(&format!("{op} all ordered")));
        let mut options = options(LanguageVersion::V2_0);
        options.locators = false;
        options.narrative = false;
        let plain = clean(&compile_with(options.clone(), &plain));
        let mut modified = clean(&compile_with(options, &modified));
        for def in &mut modified {
            let node = def["expression"].as_object_mut().unwrap();
            assert_eq!(node.remove("all"), Some(Value::Bool(true)), "{op}");
            assert_eq!(node.remove("ordered"), Some(Value::Bool(true)), "{op}");
        }
        assert_eq!(plain, modified, "{op}");
    }

    // Spot-check the element types: a Choice for unrelated elements, a typed null, and a
    // conversion of the written cast.
    let text = "library Test\ndefine A: { 1, 2 } union all { 1.5 }\n\
                define B: null union all { 2 }\ndefine C: { 1 } union all { 'a' }";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let a = expression(&defs, "A");
    let choice = &a["resultTypeSpecifier"]["elementType"];
    assert_eq!(choice["type"], "ChoiceTypeSpecifier", "{a}");
    let mut names: Vec<_> = choice["choice"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ty| ty["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, [DECIMAL, INTEGER]);
    let (_, [left, right]) = set_node(a, "Union");
    assert_eq!(left["type"], "As");
    assert_eq!(right["type"], "As");
    let (_, [null, _]) = set_node(expression(&defs, "B"), "Union");
    assert_eq!(null["type"], "As");
    assert_eq!(null["operand"]["type"], "Null");
    assert_eq!(element_of(&null["asTypeSpecifier"]), INTEGER);
    let c = expression(&defs, "C");
    let mut names: Vec<_> = c["resultTypeSpecifier"]["elementType"]["choice"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ty| ty["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, [INTEGER, STRING]);
}

#[test]
fn two_untyped_nulls_take_the_list_overload_with_a_modifier() {
    let text = "library Test\ndefine A: null union all null\n\
                define B: null intersect all ordered null\ndefine C: null except all null";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    for (def, ty) in defs.iter().zip(["Union", "Intersect", "Except"]) {
        let node = &def["expression"];
        assert_eq!(element_of(&node["resultTypeSpecifier"]), ANY, "{node}");
        let (_, operands) = set_node(node, ty);
        for operand in operands {
            assert_eq!(operand["type"], "As", "{operand}");
            assert_eq!(operand["operand"]["type"], "Null", "{operand}");
            assert_eq!(element_of(&operand["asTypeSpecifier"]), ANY, "{operand}");
        }
    }
}

#[test]
fn ordered_combine_is_union_all_ordered() {
    let text = "library Test\n\
                define A: { 1, 1, 2 }.combine({ 2, 3 }, true)\n\
                define B: { 1, 1, 2 }.combine({ 2, 3 }, false)\n\
                define C: { 1, 1, 2 }.combine({ 2, 3 })\n\
                define D: { 1 }.combine({ 'a' }, true)\n\
                define E: { { 1 } }.select(combine({ 2 }, true))\n\
                define F: { 1 }.combine({ 2 }, ((true)))";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let (flags, [left, right]) = set_node(expression(&defs, "A"), "Union");
    assert_eq!(flags, KEEP_ORDER);
    assert_eq!(integers(left), [Some(1), Some(1), Some(2)]);
    assert_eq!(integers(right), [Some(2), Some(3)]);
    assert_eq!(
        element_of(&expression(&defs, "A")["resultTypeSpecifier"]),
        INTEGER
    );
    // `false` is the unordered `union all` the appendix gives for `X.combine(Y)`.
    let (flags, [left, right]) = set_node(expression(&defs, "B"), "Union");
    assert_eq!(flags, KEEP);
    assert_eq!(integers(left), [Some(1), Some(1), Some(2)]);
    assert_eq!(integers(right), [Some(2), Some(3)]);
    // The one-argument method keeps its 1.5 translation.
    let flatten = expression(&defs, "C");
    assert_eq!(flatten["type"], "Flatten", "{flatten}");
    let lists = flatten["operand"]["element"].as_array().unwrap();
    assert_eq!(integers(&lists[0]), [Some(1), Some(1), Some(2)]);
    assert_eq!(integers(&lists[1]), [Some(2), Some(3)]);
    // Unrelated element types make a Choice, as for `union all ordered`.
    let d = expression(&defs, "D");
    assert_eq!(set_node(d, "Union").0, KEEP_ORDER);
    assert_eq!(
        d["resultTypeSpecifier"]["elementType"]["type"],
        "ChoiceTypeSpecifier"
    );
    assert_eq!(set_node(expression(&defs, "F"), "Union").0, KEEP_ORDER);
    // An implicit `$this` receiver.
    let select = expression(&defs, "E");
    let selected = &select["operand"]["let"][0]["expression"];
    let (flags, [this, other]) = set_node(selected, "Union");
    assert_eq!(flags, KEEP_ORDER);
    assert_eq!(this["type"], "AliasRef");
    assert_eq!(integers(other), [Some(2)]);
}

#[test]
fn one_argument_combine_is_the_same_under_both_versions() {
    let text = "library Test\ndefine A: { 1, 1 }.combine({ 2 })\n\
                define B: { 1 }.combine({ 'a' })\ndefine C: { 'a' }.combine({ 'b' })";
    let older = clean(&compile_in(LanguageVersion::V1_5, text));
    let newer = clean(&compile_in(LanguageVersion::V2_0, text));
    assert_eq!(older, newer);
    for def in &newer {
        assert_eq!(def["expression"]["type"], "Flatten", "{def}");
    }
}

/// Each range of `text` needs CQL 2.0 under 1.5: no ELM, a `version/required` error over it
/// naming `what`, and a note on how to select 2.0.
fn assert_gated(text: &str, ranges: &[(u32, u32)], what: &str) {
    let gated = compile_in(LanguageVersion::V1_5, text);
    assert!(gated.elm.is_none());
    let expected: Vec<_> = ranges
        .iter()
        .map(|&(start, end)| (Code::LanguageVersionRequired, start, end))
        .collect();
    assert_eq!(found(&gated), expected);
    for diagnostic in &gated.diagnostics {
        assert_eq!(diagnostic.code.as_str(), "version/required");
        assert_eq!(diagnostic.severity, Severity::Error);
        assert!(diagnostic.message.contains(what), "{diagnostic:?}");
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

#[test]
fn modifiers_need_two_point_zero() {
    let text = "library Test\n\
                define A: { 1 } union all { 2 }\n\
                define B: { 1 } | all ordered { 2 }\n\
                define C: { 1 } intersect all({ 2 })\n\
                define D: { 1 } except all ordered({ 2 })\n\
                define E: Interval[1, 2] union all Interval[2, 3]";
    // `all` cannot start a call, being reserved, and the version Diagnostic wins over the
    // interval mismatch that 2.0 reports.
    let ranges = [
        at(text, "all", 0),
        at(text, "all ordered", 0),
        at(text, "all", 2),
        at(text, "all ordered", 1),
        at(text, "all", 4),
    ];
    assert_gated(text, &ranges, "`all` set operator modifier");
}

#[test]
fn ordered_combine_needs_two_point_zero() {
    let text = "library Test\ndefine A: { 1 }.combine({ 2 }, true)\n\
                define B: { 1 }.combine({ 2 }, false)\n\
                define C: { { 1 } }.select(combine({ 2 }, true))";
    let ranges = [
        at(text, "{ 1 }.combine({ 2 }, true)", 0),
        at(text, "{ 1 }.combine({ 2 }, false)", 0),
        at(text, "combine({ 2 }, true)", 1),
    ];
    assert_gated(text, &ranges, "two-argument `combine()`");
}

#[test]
fn ordered_names_keep_their_one_point_five_meaning() {
    // `ordered` is a name before 2.0, and a reserved word from 2.0.
    let text = "library Test\ndefine ordered: { 1 }\ndefine A: { 2 } union ordered\n\
                define B: ordered | ordered";
    let defs = clean(&compile_in(LanguageVersion::V1_5, text));
    let (flags, [list, reference]) = set_node(expression(&defs, "A"), "Union");
    assert_eq!(flags, DEFAULT);
    assert_eq!(integers(list), [Some(2)]);
    assert_eq!(reference["type"], "ExpressionRef");
    assert_eq!(reference["name"], "ordered");
    let (_, operands) = set_node(expression(&defs, "B"), "Union");
    for operand in operands {
        assert_eq!(operand["name"], "ordered");
    }

    // Quoted, the name works under 2.0 as well.
    let quoted = "library Test\ndefine \"ordered\": { 1 }\n\
                  define A: { 2 } union all \"ordered\"";
    let defs = clean(&compile_in(LanguageVersion::V2_0, quoted));
    let (flags, [_, reference]) = set_node(expression(&defs, "A"), "Union");
    assert_eq!(flags, KEEP);
    assert_eq!(reference["name"], "ordered");

    // Unquoted under 2.0, it is the misplaced modifier.
    let newer = compile_in(LanguageVersion::V2_0, text);
    assert!(newer.elm.is_none());
    assert_eq!(newer.diagnostics[0].code, Code::UnexpectedToken);
}

#[test]
fn misplaced_modifiers_are_syntax_errors() {
    let cases = [
        (
            "{ 1 } union ordered { 2 }",
            "ordered",
            "`union all ordered`",
        ),
        ("{ 1 } | ordered all { 2 }", "ordered", "`| all ordered`"),
        (
            "{ 1 } intersect ordered all { 2 }",
            "ordered",
            "`intersect all ordered`",
        ),
        ("{ 1 } except all all { 2 }", "all {", "at most once"),
        (
            "{ 1 } union all ordered ordered { 2 }",
            "ordered {",
            "at most once",
        ),
        ("{ 1 } union all ordered all { 2 }", "all {", "at most once"),
    ];
    for (expression, needle, message) in cases {
        let text = format!("library Test\ndefine A: {expression}");
        let (start, _) = at(&text, needle, 0);
        let word = needle.trim_end_matches([' ', '{']);
        let end = start + u32::try_from(word.len()).unwrap();
        let compilation = compile_in(LanguageVersion::V2_0, &text);
        assert!(compilation.elm.is_none(), "{expression}");
        assert_eq!(
            found(&compilation),
            [(Code::UnexpectedToken, start, end)],
            "{expression}"
        );
        assert!(
            compilation.diagnostics[0].message.contains(message),
            "{:?}",
            compilation.diagnostics[0]
        );
    }

    // Before 2.0, `ordered all` is misplaced too, as no 1.5 expression continues it.
    let text = "library Test\ndefine A: { 1 } union ordered all { 2 }";
    let (start, end) = at(text, "ordered", 0);
    let older = compile_in(LanguageVersion::V1_5, text);
    assert_eq!(found(&older), [(Code::UnexpectedToken, start, end)]);
}

#[test]
fn modifiers_on_intervals_and_other_operands_are_rejected() {
    let text = "library Test\n\
                define A: Interval[1, 2] union all Interval[2, 3]\n\
                define B: Interval[1, 5] intersect all ordered Interval[2, 3]\n\
                define C: Interval[1, 5] except all null\n\
                define D: Interval[1, 2].combine(Interval[2, 3], true)";
    let compilation = compile_in(LanguageVersion::V2_0, text);
    assert!(compilation.elm.is_none());
    let expected = [
        at(text, "all", 0),
        at(text, "all ordered", 0),
        at(text, "all", 2),
        at(text, "true", 0),
    ]
    .map(|(start, end)| (Code::TypeMismatch, start, end));
    assert_eq!(found(&compilation), expected);
    for diagnostic in &compilation.diagnostics {
        assert!(diagnostic.message.contains("interval"), "{diagnostic:?}");
    }

    // An operand neither overload takes reports as it does without a modifier.
    let text = "library Test\ndefine A: 1 union all 2\ndefine B: { 1 } except all Interval[1, 2]";
    let compilation = compile_in(LanguageVersion::V2_0, text);
    let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::NoMatchingOverload, Code::NoMatchingOverload]);
}

#[test]
fn combine_needs_a_literal_flag_and_one_or_two_arguments() {
    let text = "library Test\nparameter Keep Boolean\n\
                define A: { 1 }.combine({ 2 }, Keep)\n\
                define B: { 1 }.combine({ 2 }, null)\n\
                define C: { 1 }.combine({ 2 }, 1 = 1)";
    let compilation = compile_in(LanguageVersion::V2_0, text);
    let expected = ["Keep)", "null)", "1 = 1)"].map(|needle| {
        let (start, end) = at(text, needle, 0);
        (Code::TypeMismatch, start, end - 1)
    });
    assert_eq!(found(&compilation), expected);

    let text =
        "library Test\ndefine A: { 1 }.combine({ 2 }, true, true)\ndefine B: { 1 }.combine()";
    for version in VERSIONS {
        let compilation = compile_in(version, text);
        let expected = [at(text, "combine", 0), at(text, "combine", 1)]
            .map(|(start, end)| (Code::NoMatchingOverload, start, end));
        assert_eq!(found(&compilation), expected, "{version:?}");
        let takes = if version == LanguageVersion::V1_5 {
            "one argument"
        } else {
            "1 or 2 arguments"
        };
        for diagnostic in &compilation.diagnostics {
            assert!(diagnostic.message.contains(takes), "{diagnostic:?}");
        }
    }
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
    const LIB: &str = "library Lib\ndefine Kept: { 1, 1 } union all { 1 }\n\
                       define Combined: { 2 }.combine({ 2 }, true)";
    let libraries = Libraries(&[("Lib", LIB)]);
    let text = "library Root\ninclude Lib called L\n\
                define A: L.Kept intersect all ordered L.Combined";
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
    let all = at(LIB, "all", 0);
    let combine = at(LIB, "{ 2 }.combine({ 2 }, true)", 0);
    let root_all = at(text, "all ordered", 0);
    // The root reports first.
    assert_eq!(
        found,
        [
            (
                "Root.cql",
                Code::LanguageVersionRequired,
                root_all.0,
                root_all.1
            ),
            ("Lib.cql", Code::LanguageVersionRequired, all.0, all.1),
            (
                "Lib.cql",
                Code::LanguageVersionRequired,
                combine.0,
                combine.1
            ),
        ]
    );

    let defs = clean(&compile_root(LanguageVersion::V2_0));
    let (flags, [left, right]) = set_node(expression(&defs, "A"), "Intersect");
    assert_eq!(flags, KEEP_ORDER);
    assert_eq!(
        (&left["libraryName"], &left["name"]),
        (&"L".into(), &"Kept".into())
    );
    assert_eq!(right["name"], "Combined");
}

#[test]
fn optional_metadata_never_changes_the_modifiers() {
    let text = "library Test\ndefine A: { 1, 1 } union all ordered { 2 }\n\
                define B: { 1 } except all { 1 }\ndefine C: { 1 }.combine({ 2 }, true)";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    for def in &defs {
        let node = &def["expression"];
        assert!(node.get("localId").is_some(), "{node}");
        assert!(node.get("locator").is_some(), "{node}");
    }
    // The narrative chunk of the `Union` holds the modifier as written.
    let union = expression(&defs, "A");
    let narrative = serde_json::to_string(&defs[0]["annotation"]).unwrap();
    assert!(narrative.contains("union all ordered"), "{narrative}");
    assert!(narrative.contains(&format!("\"r\":\"{}\"", union["localId"].as_str().unwrap())));

    let mut bare = options(LanguageVersion::V2_0);
    bare.result_types = false;
    bare.locators = false;
    bare.local_ids = false;
    bare.signatures = false;
    bare.narrative = false;
    let defs = clean(&compile_with(bare, text));
    for (def, ty, flags) in [
        (&defs[0], "Union", KEEP_ORDER),
        (&defs[1], "Except", KEEP),
        (&defs[2], "Union", KEEP_ORDER),
    ] {
        let node = &def["expression"];
        for key in [
            "localId",
            "locator",
            "resultTypeName",
            "resultTypeSpecifier",
        ] {
            assert!(node.get(key).is_none(), "{key} {node}");
        }
        assert!(
            node.get("signature")
                .is_none_or(|s| s.as_array().unwrap().is_empty()),
            "{node}"
        );
        assert_eq!(set_node(node, ty).0, flags, "{node}");
    }
}
