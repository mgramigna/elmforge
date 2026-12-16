//! CQL 2.0 `repeatAll` and the collection traversal methods of Appendix I (ADR 0010).
//! Expectations follow the 2.0 publication; the pinned Reference Translator has no 2.0 grammar,
//! so they are written independently.
//! - `X.repeatAll(<element>)` is `Repeat(X, <element>, true)`, typed as
//!   `X.select(<element>).select(<element>)`, as `X.repeat(<element>)` is
//!   (spec: 16-i-fhirpathtranslation#repeatall, #repeat; 04-logicalspecification#repeat).
//! - `X.select(<element>)` returns `all a` in 2.0, so it keeps duplicates; 1.5.3 returns `a`
//!   (spec: 16-i-fhirpathtranslation#select; FHIR-53904 in the 2.0 change log).
//! - The other traversal mappings are unchanged from 1.5.3 and emit the same ELM in both versions.
//!
//! Whether duplicates are kept is the engine's; these tests check that the ELM asks for it.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Source, compile, to_json,
};
use serde_json::Value;

const VERSIONS: [LanguageVersion; 2] = [LanguageVersion::V1_5, LanguageVersion::V2_0];

const INTEGER: &str = "{urn:hl7-org:elm-types:r1}Integer";
const STRING: &str = "{urn:hl7-org:elm-types:r1}String";
const ITEM: &str = "{urn:M}Item";

/// A Model Info `M` in which an `Item` has a list of `Item`s, as a FHIR
/// `Questionnaire.item` does, and a `Form` has a list of them.
const MODEL: &str = "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
    xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"M\" version=\"1\" url=\"urn:M\">\
    <typeInfo xsi:type=\"ClassInfo\" name=\"Item\" baseType=\"System.Any\">\
    <element name=\"linkId\" elementType=\"System.String\"/>\
    <element name=\"item\"><elementTypeSpecifier xsi:type=\"ListTypeSpecifier\" \
    elementType=\"M.Item\"/></element></typeInfo>\
    <typeInfo xsi:type=\"ClassInfo\" name=\"Form\" baseType=\"System.Any\">\
    <element name=\"item\"><elementTypeSpecifier xsi:type=\"ListTypeSpecifier\" \
    elementType=\"M.Item\"/></element></typeInfo>\
    </modelInfo>";

/// Declarations shared by the tests that use `M`.
const HEADER: &str = "library Test\nusing M\nparameter F M.Form\n";

/// Model `M` and included Libraries, by name.
#[derive(Debug)]
struct Host(&'static [(&'static str, &'static str)]);

impl Resolver for Host {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        (request.name == "M").then(|| Source::new("M.xml", MODEL))
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let (name, text) = self.0.iter().find(|(name, _)| *name == request.name)?;
        Some(Source::new(format!("{name}.cql"), *text))
    }
}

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
        &Host(&[]),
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

/// The ELM statements, from a compilation with no Diagnostics.
fn clean(compilation: &Compilation) -> Vec<Value> {
    assert!(
        compilation.diagnostics.is_empty(),
        "{:?}",
        compilation.diagnostics
    );
    let json: Value = serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    json["library"]["statements"]["def"]
        .as_array()
        .unwrap()
        .clone()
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

/// The `all` attribute, source, and element of a `Repeat` with scope `$this`.
fn repeat(node: &Value) -> (Option<bool>, &Value, &Value) {
    assert_eq!(node["type"], "Repeat", "{node}");
    assert_eq!(node["scope"], "$this", "{node}");
    let all = node.get("all").map(|all| all.as_bool().unwrap());
    (all, &node["source"], &node["element"])
}

/// Asserts `node` reads element `path` of `$this`.
fn this_element(node: &Value, path: &str) {
    assert_eq!(node["type"], "Property", "{node}");
    assert_eq!(node["path"], path, "{node}");
    assert_eq!(node["scope"], "$this", "{node}");
}

#[test]
fn repeat_all_is_a_repeat_that_keeps_duplicates() {
    let text = "library Test\ndefine A: { 1, 2 }.repeatAll($this + 1)\n\
                define B: 5.repeatAll({ $this })\ndefine C: { 1, 1 }.repeat($this + 1)";
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));

    let a = expression(&defs, "A");
    let (all, source, element) = repeat(a);
    assert_eq!(all, Some(true));
    assert_eq!(source["type"], "List");
    assert_eq!(element["type"], "Add", "{element}");
    assert_eq!(element["operand"][0]["type"], "AliasRef");
    assert_eq!(element["operand"][0]["name"], "$this");
    assert_eq!(element_of(&a["resultTypeSpecifier"]), INTEGER);

    // A singular receiver and a list-valued element still give a list of the element's items.
    let b = expression(&defs, "B");
    let (all, source, element) = repeat(b);
    assert_eq!(all, Some(true));
    assert_eq!(source["type"], "Literal");
    assert_eq!(element["type"], "List");
    assert_eq!(element_of(&b["resultTypeSpecifier"]), INTEGER);

    // `repeat` keeps its 1.5 ELM: no `all`.
    let (all, ..) = repeat(expression(&defs, "C"));
    assert_eq!(all, None);
}

#[test]
fn recursive_and_nested_projections_read_elements_of_this() {
    let text = format!(
        "{HEADER}define Items: F.item.repeatAll(item)\n\
         define Again: F.item.repeatAll(item).repeatAll(item)\n\
         define Nested: F.item.repeatAll(item.repeatAll(item))\n\
         define Grandchildren: F.item.repeatAll(item.item)\n\
         define Ids: F.item.repeatAll(item).linkId\n\
         define Inner: F.item.where(repeatAll(item).exists())\n\
         define Plain: F.item.repeat(item)"
    );
    let defs = clean(&compile_in(LanguageVersion::V2_0, &text));

    let items = expression(&defs, "Items");
    let (all, source, element) = repeat(items);
    assert_eq!(all, Some(true));
    assert_eq!(source["type"], "Property");
    assert_eq!(source["path"], "item");
    assert_eq!(source["source"]["type"], "ParameterRef");
    this_element(element, "item");
    assert_eq!(element_of(&items["resultTypeSpecifier"]), ITEM);

    // Each `repeatAll` scopes `$this` to its own receiver's items.
    let again = expression(&defs, "Again");
    let (all, inner, element) = repeat(again);
    assert_eq!(all, Some(true));
    this_element(element, "item");
    assert_eq!(repeat(inner).0, Some(true));
    assert_eq!(element_of(&again["resultTypeSpecifier"]), ITEM);

    let nested = expression(&defs, "Nested");
    let (all, _, inner) = repeat(nested);
    assert_eq!(all, Some(true));
    let (all, source, element) = repeat(inner);
    assert_eq!(all, Some(true));
    this_element(source, "item");
    this_element(element, "item");
    assert_eq!(element_of(&nested["resultTypeSpecifier"]), ITEM);

    // A path through a list-valued element projects each item, as `select` would.
    let grandchildren = expression(&defs, "Grandchildren");
    let (_, _, element) = repeat(grandchildren);
    assert_eq!(element["type"], "Flatten", "{element}");
    assert_eq!(element_of(&grandchildren["resultTypeSpecifier"]), ITEM);

    // An element of the result projects over the list.
    let ids = expression(&defs, "Ids");
    assert_eq!(element_of(&ids["resultTypeSpecifier"]), STRING);
    assert!(
        serde_json::to_string(ids).unwrap().contains("\"Repeat\""),
        "{ids}"
    );

    // Without a receiver in an iteration method's argument, `repeatAll` is a method of `$this`.
    let inner = expression(&defs, "Inner");
    let exists = &inner["where"];
    assert_eq!(exists["type"], "Exists", "{exists}");
    let (all, source, element) = repeat(&exists["operand"]);
    assert_eq!(all, Some(true));
    assert_eq!(source["type"], "AliasRef");
    assert_eq!(source["name"], "$this");
    this_element(element, "item");

    let (all, ..) = repeat(expression(&defs, "Plain"));
    assert_eq!(all, None);
}

#[test]
fn an_element_of_the_item_shadows_other_names() {
    let text = format!(
        "{HEADER}define \"item\": {{ 1 }}\n\
         define function Walk(items List<M.Item>): items.repeatAll(item)\n\
         define Let: F X let item: 5 return X.item.repeatAll(item)\n\
         define Alias: ({{ 1, 2 }}) N return {{ 3 }}.repeatAll(N)\n\
         define Index: {{ 'a' }}.repeatAll($index)"
    );
    let defs = clean(&compile_in(LanguageVersion::V2_0, &text));

    // Inside, `item` is the element, not the definition.
    let walk = expression(&defs, "Walk");
    let (_, source, element) = repeat(walk);
    assert_eq!(source["type"], "OperandRef");
    this_element(element, "item");

    let ret = &expression(&defs, "Let")["return"]["expression"];
    let (_, _, element) = repeat(ret);
    this_element(element, "item");

    // A name that is not an element of the item is an ordinary name.
    let ret = &expression(&defs, "Alias")["return"]["expression"];
    let (_, _, element) = repeat(ret);
    assert_eq!(element["type"], "AliasRef");
    assert_eq!(element["name"], "N");

    // `$index` is the iteration's index (16-i-fhirpathtranslation).
    let index = expression(&defs, "Index");
    let (_, _, element) = repeat(index);
    assert_eq!(element["type"], "Iteration", "{element}");
    assert_eq!(element_of(&index["resultTypeSpecifier"]), INTEGER);
}

#[test]
fn invalid_projections_report_without_elm() {
    // `linkId` is a String, which has no `linkId`: the element must hold for the results too.
    let text = format!(
        "{HEADER}define A: F.item.repeatAll(linkId)\ndefine B: F.item.repeatAll(nope)\n\
         define C: Missing.repeatAll($this)\ndefine D: {{ 1 }}.repeatAll()\n\
         define E: {{ 1 }}.repeatAll($this, $this)"
    );
    let compilation = compile_in(LanguageVersion::V2_0, &text);
    assert!(compilation.elm.is_none());
    let expected = [
        (Code::UnresolvedName, at(&text, "linkId", 0)),
        (Code::UnresolvedName, at(&text, "nope", 0)),
        (Code::UnresolvedName, at(&text, "Missing", 0)),
        (Code::NoMatchingOverload, at(&text, "repeatAll", 3)),
        (Code::NoMatchingOverload, at(&text, "repeatAll", 4)),
    ]
    .map(|(code, (start, end))| (code, start, end));
    assert_eq!(found(&compilation), expected);

    // `repeat` reports the same projections the same way.
    let repeat = text.replace("repeatAll", "repeat");
    let compilation = compile_in(LanguageVersion::V2_0, &repeat);
    let codes: Vec<Code> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, expected.map(|(code, ..)| code));
}

#[test]
fn repeat_all_requires_two_point_zero() {
    let text = format!(
        "{HEADER}define A: F.item.repeatAll(item)\ndefine B: {{ 1 }}.where(repeatAll($this).exists())\n\
         define C: Missing.repeatAll(item)\ndefine D: {{ 1 }}.repeatAll()"
    );
    let compilation = compile_in(LanguageVersion::V1_5, &text);
    assert!(compilation.elm.is_none());
    let expected = [
        (
            Code::LanguageVersionRequired,
            at(&text, "F.item.repeatAll(item)", 0),
        ),
        (
            Code::LanguageVersionRequired,
            at(&text, "repeatAll($this)", 0),
        ),
        // A receiver's own error stays, and a call that is not `repeatAll(<element>)` is
        // not one in 2.0 either.
        (Code::UnresolvedName, at(&text, "Missing", 0)),
        (Code::UnresolvedName, at(&text, "repeatAll", 3)),
    ]
    .map(|(code, (start, end))| (code, start, end));
    assert_eq!(found(&compilation), expected);
    let gated = &compilation.diagnostics[0];
    assert!(gated.message.contains("repeatAll()"), "{gated:?}");
    assert!(gated.message.contains("2.0"), "{gated:?}");
}

#[test]
fn local_repeat_all_functions_keep_their_one_point_five_meaning() {
    let text = "library Test\n\
                define fluent function repeatAll(xs List<Integer>, n Integer): xs\n\
                define A: { 1 }.repeatAll(2)\ndefine B: { { 1 } }.where(repeatAll(2).exists())";
    let defs = clean(&compile_in(LanguageVersion::V1_5, text));
    let a = expression(&defs, "A");
    assert_eq!(a["type"], "FunctionRef", "{a}");
    assert_eq!(a["name"], "repeatAll");
    let b = &expression(&defs, "B")["where"]["operand"];
    assert_eq!(b["type"], "FunctionRef", "{b}");
    assert_eq!(b["operand"][0]["name"], "$this");

    // In 2.0 the method takes precedence over a fluent function, as with `matchesFull`.
    let defs = clean(&compile_in(LanguageVersion::V2_0, text));
    let (all, _, element) = repeat(expression(&defs, "A"));
    assert_eq!(all, Some(true));
    assert_eq!(element["type"], "Literal");

    // When no local overload takes the call, it needs 2.0.
    let text = "library Test\n\
                define fluent function repeatAll(xs List<Integer>, s String): xs\n\
                define A: { 1 }.repeatAll(2)\ndefine B: { 1 }.repeatAll(Missing)";
    let compilation = compile_in(LanguageVersion::V1_5, text);
    let (start, end) = at(text, "{ 1 }.repeatAll(2)", 0);
    let missing = at(text, "Missing", 0);
    assert_eq!(
        found(&compilation),
        [
            (Code::LanguageVersionRequired, start, end),
            (Code::UnresolvedName, missing.0, missing.1)
        ]
    );

    // A declaration that failed keeps the call silent, as any other failed function does.
    let text = "library Test\n\
                define fluent function repeatAll(xs List<Integer>, n Integer): Missing\n\
                define A: { 1 }.repeatAll(2)";
    let missing = at(text, "Missing", 0);
    assert_eq!(
        found(&compile_in(LanguageVersion::V1_5, text)),
        [(Code::UnresolvedName, missing.0, missing.1)]
    );
}

#[test]
fn included_fluent_repeat_all_keeps_its_one_point_five_meaning() {
    const LIB: &str =
        "library Lib\ndefine fluent function repeatAll(xs List<Integer>, n Integer): xs";
    let text = "library Root\ninclude Lib called L\ndefine A: { 1 }.repeatAll(2)";
    let defs = clean(&compile(
        &Source::new("Root.cql", text),
        &Host(&[("Lib", LIB)]),
        &Cache::new(Options::default()),
    ));
    let a = expression(&defs, "A");
    assert_eq!(a["type"], "FunctionRef");
    assert_eq!(a["libraryName"], "L");
    assert_eq!(a["name"], "repeatAll");
}

#[test]
fn an_included_library_follows_the_root_version() {
    const LIB: &str = "library Lib\nusing M\nparameter F M.Form\n\
                       define Items: F.item.repeatAll(item)";
    let host = Host(&[("Lib", LIB)]);
    let text = "library Root\nusing M\ninclude Lib called L\n\
                define A: L.Items.repeatAll(item)\ndefine B: { 1 }.repeatAll($this)";
    let compile_root = |version| {
        compile(
            &Source::new("Root.cql", text),
            &host,
            &Cache::new(options(version)),
        )
    };
    let compilation = compile_root(LanguageVersion::V1_5);
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.span.source.as_str(), d.code, d.span.start, d.span.end))
        .collect();
    // The failed dependency leaves `L.Items` without a type, so only `B` reports in the root.
    let root = at(text, "{ 1 }.repeatAll($this)", 0);
    let lib = at(LIB, "F.item.repeatAll(item)", 0);
    assert_eq!(
        found,
        [
            ("Root.cql", Code::LanguageVersionRequired, root.0, root.1),
            ("Lib.cql", Code::LanguageVersionRequired, lib.0, lib.1),
        ]
    );

    let defs = clean(&compile_root(LanguageVersion::V2_0));
    let a = expression(&defs, "A");
    let (all, source, element) = repeat(a);
    assert_eq!(all, Some(true));
    assert_eq!(
        (&source["libraryName"], &source["name"]),
        (&"L".into(), &"Items".into())
    );
    this_element(element, "item");
    assert_eq!(element_of(&a["resultTypeSpecifier"]), ITEM);
}

#[test]
fn optional_metadata_never_changes_the_all_flag() {
    let text = format!("{HEADER}define A: F.item.repeatAll(item)\ndefine B: {{ 1 }}.select($this)");
    let defs = clean(&compile_in(LanguageVersion::V2_0, &text));
    let a = expression(&defs, "A");
    assert!(a.get("localId").is_some(), "{a}");
    let narrative = serde_json::to_string(&defs[0]["annotation"]).unwrap();
    assert!(narrative.contains("repeatAll"), "{narrative}");

    let defs = clean(&compile_with(bare(LanguageVersion::V2_0), &text));
    let a = expression(&defs, "A");
    for key in ["localId", "locator", "resultTypeSpecifier"] {
        assert!(a.get(key).is_none(), "{key} {a}");
    }
    assert_eq!(repeat(a).0, Some(true));
    assert_eq!(expression(&defs, "B")["return"]["distinct"], false);
}

#[test]
fn select_keeps_duplicates_in_two_point_zero() {
    let text = format!(
        "{HEADER}define A: {{ 1, 1 }}.select($this)\ndefine B: F.item.select(item)\n\
         define C: 5.select($this)"
    );
    for version in VERSIONS {
        let defs = clean(&compile_in(version, &text));
        let distinct = |node: &Value| node["return"].get("distinct").cloned();
        let keep = (version == LanguageVersion::V2_0).then_some(Value::Bool(false));

        let a = expression(&defs, "A");
        assert_eq!(a["type"], "Query", "{a}");
        assert_eq!(a["source"][0]["alias"], "$this");
        assert_eq!(a["let"][0]["identifier"], "$a");
        assert_eq!(a["return"]["expression"]["type"], "QueryLetRef");
        assert_eq!(distinct(a), keep, "{version:?}");

        // A list-valued element is flattened after the query.
        let b = expression(&defs, "B");
        assert_eq!(b["type"], "Flatten", "{b}");
        assert_eq!(distinct(&b["operand"]), keep, "{version:?}");
        assert_eq!(element_of(&b["resultTypeSpecifier"]), ITEM);

        assert_eq!(distinct(expression(&defs, "C")), keep, "{version:?}");
    }
}

#[test]
fn other_traversal_mappings_are_unchanged_in_two_point_zero() {
    // Compare unchanged Appendix I mappings and the legacy `descendents` spelling.
    let text = format!(
        "{HEADER}define Where: F.item.where(linkId = 'a')\n\
         define Exists: F.item.exists(linkId = 'a')\ndefine All: F.item.all(linkId = 'a')\n\
         define OfType: {{ 1, 'a' }}.ofType(Integer)\n\
         define Repeat: F.item.repeat(item)\n\
         define Aggregate: {{ 1, 2 }}.aggregate($total + $this, 0)\n\
         define Children: F.children()\ndefine Descendants: F.descendants()\n\
         define Skip: {{ 1, 2 }}.skip(1)\ndefine Tail: {{ 1, 2 }}.tail()\n\
         define Take: {{ 1, 2 }}.take(1)\ndefine First: {{ 1 }}.first()\n\
         define Last: {{ 1 }}.last()\ndefine Single: {{ 1 }}.single()\n\
         define Distinct: {{ 1 }}.distinct()\ndefine Count: {{ 1 }}.count()\n\
         define Empty: {{ 1 }}.empty()\ndefine Legacy: F.descendents()"
    );
    let [older, newer] = VERSIONS.map(|version| clean(&compile_in(version, &text)));
    assert_eq!(older, newer);
    assert_eq!(expression(&newer, "Descendants")["type"], "Descendants");
    assert_eq!(expression(&newer, "Legacy")["type"], "Descendents");
    assert_eq!(expression(&newer, "Single")["type"], "SingletonFrom");
}
