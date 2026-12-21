//! Conversions that a Library declares, through the public compile seam (#141).
//!
//! - `define implicit conversion` and `define explicit conversion` each make a `ConversionInfoDef`
//!   with the two types and the name of the function (spec:
//!   03-developersguide#defining-conversions, 04-logicalspecification#conversioninfodef).
//! - An implicit one is used "like any other conversion brought in with a using statement", so it is
//!   a call of its function, a `FunctionRef` (04-logicalspecification#functionref), and takes part in
//!   overload resolution with the precedence of a conversion to a simple or class type
//!   (03-developersguide#conversion-precedence, #function-resolution). It is not transitive
//!   (03-developersguide#implicit-conversions).
//! - An explicit one "can be referenced with the `convert` function"
//!   (03-developersguide#explicit-conversion), and nothing else uses it.
//! - An included Library's conversions apply "by just including the library"
//!   (03-developersguide#defining-models), directly.
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, Diagnostic, LanguageVersion, LibraryRequest, ModelInfoRequest,
    Options, Resolver, Severity, Source, compile, to_json,
};
use serde_json::{Value, json};

const FHIR: &str = r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" name="FHIR" version="4.0.1"
    url="http://hl7.org/fhir">
  <typeInfo xsi:type="ClassInfo" name="Element" baseType="System.Any">
    <element name="id" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="string" baseType="FHIR.Element">
    <element name="value" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="markdown" baseType="FHIR.string"/>
  <typeInfo xsi:type="ClassInfo" name="Period" baseType="FHIR.Element">
    <element name="start" elementType="System.DateTime"/>
    <element name="end" elementType="System.DateTime"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Coding" baseType="FHIR.Element">
    <element name="code" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Observation" baseType="FHIR.Element" retrievable="true">
    <element name="note" elementType="FHIR.string"/></typeInfo>
  <conversionInfo functionName="FHIRHelpers.ToString" fromType="FHIR.string"
    toType="System.String"/>
  <conversionInfo functionName="FHIRHelpers.ToInterval" fromType="FHIR.Period"
    toType="Interval&lt;System.DateTime&gt;"/>
</modelInfo>"#;

const HELPERS: &str = "\
library FHIRHelpers version '4.0.1'
using FHIR version '4.0.1'
define function ToString(value FHIR.string): value.value
define function ToInterval(period FHIR.Period): Interval[period.\"start\", period.\"end\"]
define function ToCode(coding FHIR.Coding): Code { code: coding.code }
";

struct Host<'a>(&'a [(&'a str, &'a str)]);

impl Resolver for Host<'_> {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        (request.name == "FHIR").then(|| Source::new("FHIR.xml", FHIR))
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let versioned = format!("{}-{}", request.name, request.version.unwrap_or_default());
        let mut libraries = self.0.iter().chain(&[("FHIRHelpers", HELPERS)]);
        let (name, text) =
            libraries.find(|(library, _)| *library == versioned || *library == request.name)?;
        Some(Source::new(format!("{name}.cql"), *text))
    }
}

fn options(version: LanguageVersion) -> Options {
    let mut options = Options::default();
    options.language_version = version;
    options
}

fn cache() -> Cache {
    Cache::new(options(LanguageVersion::V2_0))
}

fn run_on(cache: &Cache, libraries: &[(&str, &str)], text: &str) -> Compilation {
    compile(&Source::new("Root.cql", text), &Host(libraries), cache)
}

fn run(libraries: &[(&str, &str)], text: &str) -> Compilation {
    run_on(&cache(), libraries, text)
}

#[track_caller]
fn json_of(compilation: &Compilation) -> Value {
    assert_eq!(compilation.diagnostics, []);
    let elm = compilation.elm.as_ref().expect("ELM without errors");
    serde_json::from_str(&to_json(elm)).expect("ELM JSON")
}

fn found<'a>(text: &'a str, diagnostics: &[Diagnostic]) -> Vec<(Code, &'a str)> {
    let found = diagnostics.iter().map(|d| {
        assert_eq!(d.severity, Severity::Error);
        assert_eq!(d.span.source.to_string(), "Root.cql", "{d:?}");
        (d.code, &text[d.span.range()])
    });
    found.collect()
}

/// Checks that `text` gets exactly these errors, by code and text, and no ELM.
#[track_caller]
fn rejects_with(libraries: &[(&str, &str)], text: &str, expected: &[(Code, &str)]) -> Compilation {
    let compilation = run(libraries, text);
    assert!(compilation.elm.is_none());
    let diagnostics = &compilation.diagnostics;
    assert_eq!(found(text, diagnostics), expected, "{diagnostics:#?}");
    compilation
}

#[track_caller]
fn rejects(text: &str, expected: &[(Code, &str)]) -> Compilation {
    rejects_with(&[], text, expected)
}

#[track_caller]
fn has_note(compilation: &Compilation, note: &str) {
    let mut notes = compilation.diagnostics.iter().flat_map(|d| &d.notes);
    assert!(
        notes.any(|n| n.contains(note)),
        "{:#?}",
        compilation.diagnostics
    );
}

/// `value` without locators, `localId`s, annotations, result types, and empty lists.
fn semantic(value: &Value) -> Value {
    const METADATA: [&str; 6] = [
        "locator",
        "localId",
        "annotation",
        "resultTypeName",
        "resultTypeSpecifier",
        "signature",
    ];
    match value {
        Value::Object(fields) => fields
            .iter()
            .filter(|(name, value)| !METADATA.contains(&name.as_str()) && **value != json!([]))
            .map(|(name, value)| (name.clone(), semantic(value)))
            .collect(),
        Value::Array(items) => items.iter().map(semantic).collect(),
        _ => value.clone(),
    }
}

/// The full expression of the definition `name`.
#[track_caller]
fn full<'a>(elm: &'a Value, name: &str) -> &'a Value {
    let defs = elm["library"]["statements"]["def"].as_array();
    let def = defs.and_then(|defs| defs.iter().find(|def| def["name"] == name));
    &def.expect("a statement of that name")["expression"]
}

#[track_caller]
fn expression(elm: &Value, name: &str) -> Value {
    semantic(full(elm, name))
}

fn conversion_defs(elm: &Value) -> Vec<Value> {
    let defs = elm["library"]["infoDefs"]["def"].as_array();
    let defs = defs.into_iter().flatten();
    defs.filter(|def| def["type"] == "ConversionInfoDef")
        .map(semantic)
        .collect()
}

fn system(name: &str) -> String {
    format!("{{urn:hl7-org:elm-types:r1}}{name}")
}

fn named(name: &str) -> Value {
    json!({ "type": "NamedTypeSpecifier", "name": name })
}

fn reference(name: &str) -> Value {
    json!({ "type": "ExpressionRef", "name": name })
}

/// A call of a function of the Library itself.
fn call(name: &str, operand: &Value) -> Value {
    json!({ "type": "FunctionRef", "name": name, "operand": [operand] })
}

/// A call of a function of the include `library`.
fn call_in(library: &str, name: &str, operand: &Value) -> Value {
    json!({ "type": "FunctionRef", "libraryName": library, "name": name, "operand": [operand] })
}

fn quantity(value: u32) -> Value {
    json!({ "type": "Quantity", "value": value, "unit": "mg" })
}

/// A class type with an implicit conversion to a Quantity and an explicit one to a String.
const DOSE: &str = "\
define type Dose { amount Decimal }
define implicit conversion from Dose to Quantity using ToMg
define explicit conversion from Dose to String using Show
define function ToMg(dose Dose): Quantity { value: dose.amount, unit: 'mg' }
define function Show(dose Dose): 'a dose'
define D: Dose { amount: 1.0 }
";

/// The ELM of `body` after [`DOSE`].
#[track_caller]
fn dosed(body: &str) -> Value {
    json_of(&run(&[], &format!("library Root\n{DOSE}{body}")))
}

/// Checks that `body` after [`DOSE`] gets exactly these errors.
#[track_caller]
fn rejects_dosed(body: &str, expected: &[(Code, &str)]) -> Compilation {
    rejects(&format!("library Root\n{DOSE}{body}"), expected)
}

// The declaration and its ELM.

// spec: 04-logicalspecification#conversioninfodef
#[test]
fn elm_has_the_types_and_the_function_of_each_conversion() {
    let elm = dosed("");
    assert_eq!(
        conversion_defs(&elm),
        [
            json!({
                "type": "ConversionInfoDef",
                "fromTypeSpecifier": named("{Root}Dose"),
                "toTypeSpecifier": named(&system("Quantity")),
                "functionName": "Root.ToMg",
            }),
            json!({
                "type": "ConversionInfoDef",
                "fromTypeSpecifier": named("{Root}Dose"),
                "toTypeSpecifier": named(&system("String")),
                "functionName": "Root.Show",
            }),
        ]
    );
    // The declarations are in source order, whatever they declare.
    let defs = elm["library"]["infoDefs"]["def"].as_array().expect("defs");
    let kinds: Vec<&Value> = defs.iter().map(|def| &def["type"]).collect();
    assert_eq!(
        kinds,
        ["ClassInfoDef", "ConversionInfoDef", "ConversionInfoDef"]
    );
}

#[test]
fn elm_without_optional_metadata_keeps_the_conversion_and_its_call() {
    let mut bare = options(LanguageVersion::V2_0);
    bare.result_types = false;
    bare.locators = false;
    bare.local_ids = false;
    bare.signatures = false;
    bare.narrative = false;
    let text = format!("library Root\n{DOSE}define X: D < 5 'mg'");
    let elm = json_of(&run_on(&Cache::new(bare), &[], &text));
    let bare_name =
        |name: &str| json!({ "type": "NamedTypeSpecifier", "name": name, "annotation": [] });
    assert_eq!(
        elm["library"]["infoDefs"]["def"][1],
        json!({
            "type": "ConversionInfoDef",
            "annotation": [],
            "fromTypeSpecifier": bare_name("{Root}Dose"),
            "toTypeSpecifier": bare_name(&system("Quantity")),
            "functionName": "Root.ToMg",
        })
    );
    assert_eq!(
        expression(&elm, "X"),
        json!({ "type": "Less", "operand": [call("ToMg", &reference("D")), quantity(5)] })
    );
}

#[test]
fn metadata_and_narrative_cover_the_declaration() {
    let text = "library Root\n// How much.\n\
                define private implicit conversion from Dose to Quantity using ToMg\n\
                define type Dose { amount Decimal }\n\
                define function ToMg(dose Dose): Quantity { value: dose.amount, unit: 'mg' }\n\
                define X: Dose { amount: 1.0 } < 5 'mg'";
    let elm = json_of(&run(&[], text));
    let def = &elm["library"]["infoDefs"]["def"][0];
    assert_eq!(def["type"], "ConversionInfoDef");
    assert_eq!(def["locator"], "3:1-3:67");
    assert_eq!(def["fromTypeSpecifier"]["locator"], "3:41-3:44");
    assert_eq!(def["fromTypeSpecifier"]["resultTypeName"], "{Root}Dose");
    assert_eq!(def["toTypeSpecifier"]["locator"], "3:49-3:56");
    let r = |node: &Value| node["localId"].clone();
    assert_eq!(
        def["annotation"][0]["s"],
        json!({ "value": ["// How much.\n", { "r": r(def), "value": [
            "define private implicit conversion from ",
            { "r": r(&def["fromTypeSpecifier"]), "value": ["Dose"] },
            " to ",
            { "r": r(&def["toTypeSpecifier"]), "value": ["Quantity"] },
            " using ToMg",
        ] }] })
    );
    // The call has the type of the function's result and its signature, at the operand.
    let call = &full(&elm, "X")["operand"][0];
    assert_eq!(call["type"], "FunctionRef");
    assert_eq!(call["resultTypeName"], system("Quantity"));
    assert_eq!(call["signature"][0]["name"], "{Root}Dose");
    // It is no text of its own.
    assert_eq!(call["locator"], Value::Null);
}

/// The example in README.md.
#[test]
fn the_documented_example_compiles() {
    let readme = include_str!("../../../README.md");
    let example = readme
        .split("```cql\n")
        .find_map(|block| {
            let (example, _) = block.split_once("```")?;
            example.starts_with("library Dosing").then_some(example)
        })
        .expect("the example");
    let text = format!("{example}define X: Dose {{ amount: 1.0 }} < 5 'mg'");
    let elm = json_of(&run(&[], &text));
    assert_eq!(expression(&elm, "X")["operand"][0]["name"], "ToMilligrams");
}

// Implicit use.

// spec: 03-developersguide#implicit-conversions
#[test]
fn an_implicit_conversion_applies_wherever_one_is_allowed() {
    let elm = dosed(
        "define function Half(q Quantity): q / 2.0\n\
         define fluent function twice(q Quantity): q * 2.0\n\
         define Function: Half(D)\n\
         define Fluent: D.twice()\n\
         define Operator: D + 5 'mg'\n\
         define Both: D < D\n\
         define Element: Tuple { q: D }.q + 1 'mg'\n\
         define Instance: Ratio { numerator: D, denominator: 5 'mg' }\n\
         define Filtered: ({ D }) X where X < 5 'mg' return Half(X)\n\
         define InList: D in { 5 'mg' }\n\
         define Whole: Interval[D, 5 'mg']",
    );
    let d = reference("D");
    let to_mg = call("ToMg", &d);
    assert_eq!(expression(&elm, "Function"), call("Half", &to_mg));
    assert_eq!(expression(&elm, "Fluent"), call("twice", &to_mg));
    assert_eq!(
        expression(&elm, "Operator"),
        json!({ "type": "Add", "operand": [to_mg, quantity(5)] })
    );
    assert_eq!(
        expression(&elm, "Both"),
        json!({ "type": "Less", "operand": [to_mg, to_mg] })
    );
    assert_eq!(expression(&elm, "Instance")["element"][0]["value"], to_mg);
    let alias = json!({ "type": "AliasRef", "name": "X" });
    let filtered = expression(&elm, "Filtered");
    // The source keeps its type; its elements convert where they are used.
    assert_eq!(filtered["source"][0]["expression"]["element"], json!([d]));
    assert_eq!(filtered["where"]["operand"][0], call("ToMg", &alias));
    assert_eq!(
        filtered["return"]["expression"],
        call("Half", &call("ToMg", &alias))
    );
}

#[test]
fn a_condition_and_a_list_convert() {
    let elm = json_of(&run(
        &[],
        "library Root\n\
         define type Flag { on Boolean }\n\
         define implicit conversion from Flag to Boolean using IsOn\n\
         define function IsOn(flag Flag): flag.on\n\
         define F: Flag { on: true }\n\
         define If: if F then 1 else 2\n\
         define Where: ({ 1 }) N where F\n\
         define Not: not F\n\
         define All: AllTrue({ F, F })",
    ));
    let is_on = call("IsOn", &reference("F"));
    assert_eq!(expression(&elm, "If")["condition"], is_on);
    assert_eq!(expression(&elm, "Where")["where"], is_on);
    assert_eq!(expression(&elm, "Not")["operand"], is_on);
    // Element by element, as a list converts with System's conversions.
    let source = &expression(&elm, "All")["source"];
    assert_eq!(source["type"], "Query");
    let element = &source["return"]["expression"];
    assert_eq!(element["name"], "IsOn");
    assert_eq!(element["operand"][0]["type"], "AliasRef");
}

// spec: 03-developersguide#default-values-for-parameters
#[test]
fn a_constant_position_cannot_call_the_function() {
    let with = |parameter: &str| format!("library Root\n{parameter}\n{DOSE}");
    let compilation = rejects(
        &with("parameter P Quantity default Dose { amount: 1.0 }"),
        &[(Code::NonConstantDefault, "Dose { amount: 1.0 }")],
    );
    has_note(
        &compilation,
        "the conversion from Root.Dose to Quantity calls it",
    );
    rejects_dosed(
        "// @constraint: error\ndefine C: Dose { amount: 1.0 } < 5 'mg'",
        &[(Code::ConstraintOutOfScope, "Dose { amount: 1.0 }")],
    );
    // An explicit conversion is refused as such.
    rejects(
        &with("parameter P String default Dose { amount: 1.0 }"),
        &[(Code::TypeMismatch, "Dose { amount: 1.0 }")],
    );
    let library = ("L", "library L\nparameter P Quantity\ndefine X: P");
    let text =
        |value: &str| format!("library Root\ninclude L bind {{ P: {value} }}\n{DOSE}define Y: L.X");
    json_of(&run(&[library], &text("5 'mg'")));
    rejects_with(
        &[library],
        &text("Dose { amount: 1.0 }"),
        &[(Code::BindOutOfScope, "Dose { amount: 1.0 }")],
    );
}

// A function's result is not converted, as with System's conversions.
#[test]
fn a_function_result_is_not_converted() {
    json_of(&run(
        &[],
        &format!("library Root\n{DOSE}define function F(d Dose) returns Dose: d"),
    ));
    rejects_dosed(
        "define function F(d Dose) returns Quantity: d",
        &[(Code::TypeMismatch, "d")],
    );
}

// spec: 03-developersguide#implicit-conversions: "Implicit conversion in CQL is not transitive"
#[test]
fn conversions_do_not_chain() {
    let types = "define type A { x Integer }\ndefine type B { x Integer }\n\
                 define implicit conversion from A to B using ToB\n\
                 define implicit conversion from B to Integer using ToInt\n\
                 define function ToB(a A): B { x: a.x }\n\
                 define function ToInt(b B): b.x\n\
                 define function Want(i Integer): i\n\
                 define function WantDecimal(d Decimal): d\n\
                 define V: A { x: 1 }\n";
    let text = format!("library Root\n{types}define X: Want(V)");
    rejects(&text, &[(Code::NoMatchingOverload, "Want")]);
    let text = format!("library Root\n{types}define X: convert V to Integer");
    rejects(&text, &[(Code::TypeMismatch, "convert V to Integer")]);
    // Nor is one of System's added.
    let text = format!("library Root\n{types}define X: WantDecimal(convert V to B)");
    rejects(&text, &[(Code::NoMatchingOverload, "WantDecimal")]);
    let elm = json_of(&run(
        &[],
        &format!("library Root\n{types}define X: Want(convert V to B)"),
    ));
    assert_eq!(
        expression(&elm, "X"),
        call("Want", &call("ToInt", &call("ToB", &reference("V"))))
    );
}

// Explicit use.

// spec: 03-developersguide#explicit-conversion
#[test]
fn an_explicit_conversion_is_only_for_convert() {
    let elm = dosed("define S: convert D to String\ndefine Q: convert D to Quantity");
    assert_eq!(expression(&elm, "S"), call("Show", &reference("D")));
    assert_eq!(expression(&elm, "Q"), call("ToMg", &reference("D")));

    let takes = "define function Want(s String): s\n";
    let note = "the conversion from Root.Dose to String is explicit; write `convert … to String`";
    for (body, code, at) in [
        ("define X: Want(D)", Code::NoMatchingOverload, "Want"),
        ("define X: Length(D)", Code::NoMatchingOverload, "Length(D)"),
        ("define X: D & 'x'", Code::TypeMismatch, "D"),
        ("define X: Code { code: D }", Code::TypeMismatch, "D"),
    ] {
        let compilation = rejects_dosed(&format!("{takes}{body}"), &[(code, at)]);
        has_note(&compilation, note);
    }
}

// `ToString` and the like are functions of their own; a conversion does not add one.
#[test]
fn a_conversion_adds_no_function() {
    let elm = dosed("define Y: ToMg(D)");
    assert_eq!(expression(&elm, "Y"), call("ToMg", &reference("D")));
    // System's `ToQuantity` takes what converts to its operand implicitly.
    rejects_dosed(
        "define X: ToQuantity(D)",
        &[(Code::NoMatchingOverload, "ToQuantity(D)")],
    );
}

// Overload resolution.

// spec: 03-developersguide#function-resolution
#[test]
fn overloads_rank_a_conversion_by_its_target() {
    // An exact match and a supertype are before any conversion.
    let elm = dosed(
        "define function F(d Dose): 1\ndefine function F(q Quantity): 2\n\
         define function G(a Any): 1\ndefine function G(q Quantity): 2\n\
         define X: F(D)\ndefine Y: G(D)",
    );
    assert_eq!(expression(&elm, "X"), call("F", &reference("D")));
    assert_eq!(expression(&elm, "Y")["operand"][0]["name"], "D");
    // A conversion to a simple type is before one to a class type.
    let both = "library Root\ndefine type T { x Integer }\ndefine type U { x Integer }\n\
                define implicit conversion from T to U using ToU\n\
                define implicit conversion from T to Integer using ToI\n\
                define implicit conversion from T to Boolean using ToB\n\
                define function ToU(t T): U { x: t.x }\n\
                define function ToI(t T): t.x\n\
                define function ToB(t T): true\n\
                define V: T { x: 1 }\n";
    let elm = json_of(&run(
        &[],
        &format!(
            "{both}define function F(u U): 1\ndefine function F(i Integer): 2\ndefine X: F(V)"
        ),
    ));
    assert_eq!(
        expression(&elm, "X"),
        call("F", &call("ToI", &reference("V")))
    );
    // Two of one rank are ambiguous.
    let compilation = rejects(
        &format!(
            "{both}define function F(b Boolean): 1\ndefine function F(i Integer): 2\ndefine X: F(V)"
        ),
        &[(Code::AmbiguousCall, "F")],
    );
    assert_eq!(compilation.diagnostics.len(), 1);
}

/// Every order of `items`.
fn permutations<'a>(items: &[&'a str]) -> Vec<Vec<&'a str>> {
    let Some((first, rest)) = items.split_first() else {
        return vec![Vec::new()];
    };
    let mut all = Vec::new();
    for order in permutations(rest) {
        for at in 0..=order.len() {
            let mut order = order.clone();
            order.insert(at, *first);
            all.push(order);
        }
    }
    all
}

// ADR 0008: the order of declarations never chooses an overload.
#[test]
fn the_order_of_declarations_changes_nothing() {
    let parts = [
        "define type T extends B { y Integer }\ndefine type B { x Integer }\n",
        "define implicit conversion from B to Quantity using Q1\n",
        "define implicit conversion from T to Quantity using Q2\n",
        "define function Q1(b B): 1 'mg'\ndefine function Q2(t T): 2 'mg'\n",
        "define function F(q Quantity): q\ndefine function F(s String): s\n",
        "define X: F(T { x: 1, y: 2 })\ndefine Y: F(B { x: 1 })\n",
    ];
    for order in permutations(&parts) {
        let elm = json_of(&run(&[], &format!("library Root\n{}", order.concat())));
        assert_eq!(expression(&elm, "X")["operand"][0]["name"], "Q2");
        assert_eq!(expression(&elm, "Y")["operand"][0]["name"], "Q1");
    }
    // An ambiguous call stays so.
    let parts = [
        "define type T { x Integer }\n",
        "define implicit conversion from T to Integer using I\n",
        "define implicit conversion from T to String using S\n",
        "define function I(t T): 1\ndefine function S(t T): 'a'\n",
        "define X: F(T { x: 1 })\n",
        "define function F(i Integer): i\ndefine function F(s String): s\n",
    ];
    for order in permutations(&parts) {
        let text = format!("library Root\n{}", order.concat());
        rejects(&text, &[(Code::AmbiguousCall, "F")]);
    }
}

#[test]
fn a_subtype_converts_as_its_nearest_base_does() {
    let types = "library Root\nusing FHIR version '4.0.1'\ninclude FHIRHelpers version '4.0.1'\n\
                 define function Want(s String): s\n\
                 define V: FHIR.markdown { value: 'a' }\n\
                 define X: Want(V)\n";
    // The Model Info converts the base type `string`.
    let elm = json_of(&run(&[], types));
    let helper = call_in("FHIRHelpers", "ToString", &reference("V"));
    assert_eq!(expression(&elm, "X"), call("Want", &helper));
    // One that the Library declares does not replace it, so one for the type itself never applies.
    let with = |from: &str| {
        format!(
            "{types}define implicit conversion from FHIR.{from} to String using Mine\n\
             define function Mine(e FHIR.{from}): 'mine'"
        )
    };
    let elm = json_of(&run(&[], &with("Element")));
    assert_eq!(expression(&elm, "X"), call("Want", &helper));
    rejects(
        &with("markdown"),
        &[(Code::ConversionRedundant, "FHIR.markdown to String")],
    );
    // Of those that Libraries declare, the nearest is used.
    let elm = json_of(&run(
        &[],
        "library Root\ndefine type A { x Integer }\ndefine type B extends A { y Integer }\n\
         define type C extends B { z Integer }\n\
         define implicit conversion from A to Integer using OfA\n\
         define implicit conversion from B to Integer using OfB\n\
         define function OfA(a A): 1\ndefine function OfB(b B): 2\n\
         define V: C { x: 1, y: 1, z: 1 }\ndefine X: V * 2",
    ));
    assert_eq!(expression(&elm, "X")["operand"][0]["name"], "OfB");
}

#[test]
fn structured_types_convert_as_a_whole() {
    let elm = json_of(&run(
        &[],
        "library Root\nparameter C Choice<Integer, Date>\ndefine type T { x Integer }\n\
         define implicit conversion from List<T> to Integer using Sum1\n\
         define implicit conversion from Interval<Integer> to T using Low\n\
         define implicit conversion from Tuple { a Integer } to T using OfTuple\n\
         define explicit conversion from Integer to List<T> using Repeat\n\
         define explicit conversion from Choice<Integer, Date> to T using OfChoice\n\
         define function Sum1(l List<T>): 1\n\
         define function Low(i Interval<Integer>): T { x: start of i }\n\
         define function OfTuple(t Tuple { a Integer }): T { x: t.a }\n\
         define function Repeat(i Integer): { T { x: i } }\n\
         define function OfChoice(c Choice<Integer, Date>): T { x: 1 }\n\
         define function Want(t T): t.x\n\
         define FromList: 1 + { T { x: 1 } }\n\
         define FromInterval: Want(Interval[1, 2])\n\
         define FromTuple: Want(Tuple { a: 1 })\n\
         define ToList: convert 1 to List<T>\n\
         define FromChoice: convert C to T",
    ));
    let name = |definition: &str, at: &str| {
        let value = expression(&elm, definition);
        value.pointer(at).cloned().unwrap_or(value)
    };
    assert_eq!(name("FromList", "/operand/1/name"), "Sum1");
    assert_eq!(name("FromInterval", "/operand/0/name"), "Low");
    assert_eq!(name("FromTuple", "/operand/0/name"), "OfTuple");
    assert_eq!(name("ToList", "/name"), "Repeat");
    assert_eq!(name("FromChoice", "/name"), "OfChoice");
    let defs = conversion_defs(&elm);
    assert_eq!(
        defs[0]["fromTypeSpecifier"],
        json!({ "type": "ListTypeSpecifier", "elementType": named("{Root}T") })
    );
    assert_eq!(defs[4]["fromTypeSpecifier"]["type"], "ChoiceTypeSpecifier");
}

// The interval operators do not prefer the conversion that is declared first.
#[test]
fn two_interval_targets_are_ambiguous() {
    let types = "library Root\ndefine type T { x Integer }\n\
                 define function I(t T): Interval[1, 2]\n\
                 define function D(t T): Interval[@2020, @2021]\n\
                 define V: T { x: 1 }\n";
    let to_integer = "define implicit conversion from T to Interval<Integer> using I\n";
    let to_date = "define implicit conversion from T to Interval<Date> using D\n";
    let elm = json_of(&run(
        &[],
        &format!("{types}{to_integer}define X: width of V\ndefine Y: start of V"),
    ));
    let converted = call("I", &reference("V"));
    assert_eq!(expression(&elm, "X")["operand"], converted);
    assert_eq!(expression(&elm, "Y")["operand"], converted);
    let both = [
        format!("{types}{to_integer}{to_date}define X: start of V"),
        format!("{types}{to_date}{to_integer}define X: start of V"),
    ];
    let found = both.map(|text| {
        let compilation = run(&[], &text);
        assert!(compilation.elm.is_none());
        let first = &compilation.diagnostics[0];
        assert_eq!(compilation.diagnostics.len(), 1);
        (first.code, first.message.clone(), first.notes.clone())
    });
    assert_eq!(found[0], found[1]);
}

// Declaring a conversion never changes what compiled without it (ADR 0008).

/// Types, values, and functions that the expressions below use.
const VALUES: &str = "\
library Root
using FHIR version '4.0.1'
include FHIRHelpers version '4.0.1'
include Tools
codesystem CS: 'cs'
valueset VS: 'vs'
code CodeA: 'a' from CS
parameter Mixed Choice<Integer, String>
parameter Wide Choice<Integer, Date, T>
parameter When Choice<Date, Interval<Date>>
define type T { x Integer }
define type U { y String }
define VT: T { x: 1 }
define VU: U { y: 'a' }
define D: @2021-01-01
define DT: @2021-01-01T00:00:00.0
define ID: Interval[@2021-01-01, @2021-02-01]
define II: Interval[1, 5]
define LI: { 1, 2, 3 }
define LT: { T { x: 1 } }
define Period: FHIR.Period { start: @2020-01-01T00:00:00.0 }
define Text: FHIR.string { value: 'a' }
define function Number(d Decimal): d
define function Any1(a Any): a
define function Pick(d Decimal): 1
define function Pick(t T): 2
define function Pick(i Interval<Integer>): 3
define function Pick(l List<Integer>): 4
define function Wants(c Choice<T, Decimal>): c
define function WantsText(c Choice<Code, Date, String>): c
define function ToString(t T): 'a T'
define function Length(t T): 1
define fluent function plus(d Decimal, i Integer): d + i
define fluent function size(t T): 1
define fluent function onlyT(t T): 1
define function onlyT(i Decimal): 2
";

/// Fluent functions of an included Library.
const TOOLS: &str = "library Tools\ndefine fluent function size(d Decimal): 2\n\
                     define fluent function twice(q Quantity): q * 2.0";

/// Implicit conversions that apply to the operands of [`EXPRESSIONS`].
const APPLICABLE: &[(&str, &str)] = &[
    ("Date", "Interval<Date>"),
    ("Date", "Integer"),
    ("Date", "T"),
    ("DateTime", "Interval<DateTime>"),
    ("DateTime", "List<DateTime>"),
    ("Integer", "T"),
    ("Integer", "Interval<Integer>"),
    ("Integer", "List<Integer>"),
    ("Decimal", "Integer"),
    ("Decimal", "U"),
    ("Boolean", "List<Boolean>"),
    ("Quantity", "Decimal"),
    ("Quantity", "Interval<Quantity>"),
    ("String", "Code"),
    ("String", "U"),
    ("String", "Interval<String>"),
    ("String", "List<String>"),
    ("Code", "String"),
    ("Code", "List<Code>"),
    ("T", "List<T>"),
    ("T", "Interval<Integer>"),
    ("T", "Integer"),
    ("T", "Decimal"),
    ("T", "U"),
    ("U", "T"),
    ("U", "String"),
    ("Interval<Integer>", "Integer"),
    ("Interval<Integer>", "List<Integer>"),
    ("Interval<Date>", "Date"),
    ("Interval<Date>", "Interval<Integer>"),
    ("List<Integer>", "Integer"),
    ("List<Integer>", "Interval<Integer>"),
    ("List<Integer>", "Boolean"),
    ("List<T>", "T"),
    ("List<T>", "List<Integer>"),
    ("FHIR.Period", "Date"),
    ("FHIR.Period", "DateTime"),
    ("FHIR.Period", "Interval<Date>"),
    ("FHIR.string", "Integer"),
    ("FHIR.string", "Code"),
    ("Choice<Integer, Date, T>", "String"),
];

/// One expression a line, each of which compiles without a declared conversion.
const EXPRESSIONS: &str = "\
@2021-01-01 1 day before @2021-01-02
@2021-01-01 1 day or more before @2021-01-02
@2021-01-01 more than 1 day after @2021-01-02
@2021-01-01 1 day or less on or before @2021-01-02
@2021-01-01 less than 1 day after ID
ID 1 day or more after D
D within 3 days of @2021-01-02
D properly within 3 days of @2021-01-02
D within 3 days of ID
D within 3 days of start ID
DT within 3 days of Period
Period 1 day before DT
D before @2021-01-02
D after ID
ID before D
D on or before @2021-01-02
D on or before ID
ID on or after D
D on or before day of ID
ID same or before ID
D same day as @2021-01-02
D same day or before @2021-01-02
DT on or before Period
When on or before D
When before ID
'a' on or before Interval['b', 'c']
D during ID
D during day of ID
D included in ID
ID included in ID
ID includes D
ID includes start ID
ID properly includes D
ID properly includes ID
D properly included in ID
DT during Period
Period includes DT
start of Period
D between @2021-01-01 and @2021-02-01
D properly between @2021-01-01 and @2021-02-01
1 between 0 and 5
1 properly between 0 and 5
ID starts ID
ID ends ID
ID meets ID
ID meets before ID
ID overlaps ID
ID overlaps after ID
Interval[1, 2] overlaps Interval[1.0, 2.0]
start of ID
end of II
width of II
point from Interval[1, 1]
days between D and @2021-02-01
duration in days of ID
difference in days between D and DT
1 in II
1 in LI
1 in Interval[1.0, 2.0]
1 in { 1.0, 2.0 }
II contains 1
LI contains 1
LI properly includes 1
LI includes 1
LI includes { 1 }
1 included in LI
1 properly included in LI
VT in LT
LT contains VT
LI includes null
II includes null
null in LI
CodeA in VS
CodeA ~ CodeA
CodeA in { CodeA }
exists LI
exists LT
distinct LI
flatten { LI, LI }
singleton from LI
singleton from LT
First(LT)
Last(LI)
IndexOf(LI, 1)
Count(LT)
Sum(LI)
Avg(LI)
Max(LI)
Min({ D })
AllTrue({ true, false })
expand II per 1
collapse { II, II }
if true then 1 else 2.0
if true then 1 else 'a'
if true then D else DT
if true then D else ID
if true then VT else 1
if true then VT else VU
if true then VT else LT
if true then LI else 1
if true then null else VT
case when true then 1 when false then VT else 'a' end
case when true then D else ID end
case 1 when 1.0 then 'a' else 'b' end
case Mixed when 1 then 'a' else 'b' end
{ 1, 2.0 }
{ 1, 'a' }
{ 1, VT }
{ VT, VU }
{ D, ID }
{ II, 1 }
{ VT, LT }
List<Decimal> { 1, 2 }
List<Choice<T, Decimal>> { 1, VT }
Interval[1, 2.0]
Interval[D, DT]
1 + 1
1 + 1.0
1 + 1 'mg'
1.0 * 2 'mg'
1 / 2
-1
1 div 2
D + 1 day
@T10:00 + 1
DT - 1 day
'a' + 'b'
'a' & 'b'
'a' & null
Text & 'b'
Text + 'b'
Text = 'a'
Text in { 'a' }
Length(Text)
1 < 2
1 < 2.0
1 < 2 'mg'
1 = 1.0
1 != 2
D = DT
D < DT
1 ~ 1
'a' = 'b'
II = II
LI = LI
VT = VT
VT ~ VT
Mixed = 1
Mixed = 'a'
Mixed = Mixed
Wide = 1
true and null
not true
LI[0]
LT[0]
LT[0].x
'abc'[0]
Substring('abc', 1)
Coalesce(1, 2)
Coalesce(1, 2.0)
Coalesce(null, 1)
Coalesce(1.0, null, 2)
Coalesce(LI)
Coalesce(VT, null)
LI union { 1.0 }
LI union LT
LI union { 'a' }
LI intersect { 1 }
LI except { 1 }
II union II
LT union { VU }
Number(1)
Any1(1)
Pick(1)
Pick(VT)
Pick(II)
Pick(LI)
Wants(1)
Wants(VT)
Wants(2.0)
Wants(null)
WantsText(CodeA)
WantsText('a')
WantsText(D)
ToString(1)
ToString(D)
ToString(VT)
Length('abc')
Length(LI)
Length(VT)
(1).plus(2)
(2.5).size()
(1).size()
VT.size()
(1).twice()
'abc'.length()
LI.where($this > 1)
LI.select($this + 1)
LI.exists($this = 1)
LI.select(onlyT(1))
LI.all($this > 0)
LI.combine({ 2.0 })
LI.combine({ 'a' })
LI.count()
true.iif(1, 'a')
true.iif(1, 2.0)
convert 1 to Decimal
convert 1 to String
convert '1' to Integer
convert Text to String
convert Period to Interval<DateTime>
convert Mixed to Integer
Mixed as Integer
Wide as T
Wide is T
1 is Decimal
(LI) X where X > 1
(LI) X where X = 1.0 return X + 1
(LI) X return Tuple { x: X }
(LI) X sort desc
(LT) X return X.x
(LT) X sort by x
(VT) X return X.x
(D) X return X
(LI) X with LI Y such that X = Y
(LI) X aggregate R starting 0: R + X
(LI) X aggregate R starting 0.0: R + X
from LI X, LT Y where X = 1 return Y
from LI X, LT Y
Quantity { value: 1, unit: 'mg' }
Ratio { numerator: 1 'mg', denominator: 1 }
Code { code: 'a' }
Tuple { a: 1, b: D }
year from D
date from DT
ToDate(DT)
ToQuantity(1)
Round(1)
Abs(1)
minimum Integer
predecessor of 1
successor of D
CalculateAgeInYearsAt(D, DT)
CalculateAgeInYears(D)
[FHIR.Observation]
[FHIR.Observation: note = VU]
[FHIR.Observation: note in LT]
";

/// [`VALUES`] with a definition of each expression, then the declared `conversions`.
fn with_conversions(expressions: &[&str], conversions: &[(&str, &str)]) -> String {
    use std::fmt::Write as _;
    let mut text = VALUES.to_owned();
    for (index, expression) in expressions.iter().enumerate() {
        writeln!(text, "define X{index}: {expression}").expect("a String");
    }
    for (index, (from, to)) in conversions.iter().enumerate() {
        writeln!(
            text,
            "define implicit conversion from {from} to {to} using Convert{index}\n\
             define function Convert{index}(v {from}) returns {to}: external"
        )
        .expect("a String");
    }
    text
}

/// Everything ELM has of each definition but the functions of the conversions.
#[track_caller]
fn statements(compilation: &Compilation) -> Vec<(String, Value)> {
    let warnings = compilation.diagnostics.iter();
    let errors: Vec<_> = warnings.filter(|d| d.severity == Severity::Error).collect();
    assert_eq!(errors, [] as [&Diagnostic; 0]);
    let elm = compilation.elm.as_ref().expect("ELM without errors");
    let elm: Value = serde_json::from_str(&to_json(elm)).expect("ELM JSON");
    let defs = elm["library"]["statements"]["def"].as_array();
    defs.expect("statements")
        .iter()
        .map(|def| {
            (
                def["name"].as_str().expect("a name").to_owned(),
                def.clone(),
            )
        })
        .filter(|(name, _)| !name.starts_with("Convert"))
        .collect()
}

#[test]
fn a_declared_conversion_never_changes_what_compiles_without_it() {
    let expressions: Vec<&str> = EXPRESSIONS.lines().collect();
    let tools = [("Tools", TOOLS)];
    let compile = |conversions: &[(&str, &str)]| {
        let compilation = run(&tools, &with_conversions(&expressions, conversions));
        (statements(&compilation), compilation.diagnostics)
    };
    let (expected, warnings) = compile(&[]);
    let check = |conversions: &[(&str, &str)]| {
        let (found, diagnostics) = compile(conversions);
        for (found, expected) in found.iter().zip(&expected) {
            let index = found.0.strip_prefix('X').and_then(|n| n.parse().ok());
            let expression = index.map(|index: usize| expressions[index]);
            assert_eq!(found, expected, "{expression:?} {conversions:?}");
        }
        assert_eq!(found.len(), expected.len());
        assert_eq!(diagnostics, warnings, "{conversions:?}");
    };
    check(APPLICABLE);
    // One can hide what another does, as two are ambiguous where one is not.
    for conversion in APPLICABLE {
        check(&[*conversion]);
    }
}

// The conversion does apply where the same phrase has no other meaning.
#[test]
fn an_interval_conversion_makes_only_what_is_no_point_an_interval() {
    let elm = json_of(&run(
        &[],
        "library Root\ndefine type Stay { from1 Date }\n\
         define implicit conversion from Stay to Interval<Date> using During\n\
         define implicit conversion from Date to Interval<Date> using Window\n\
         define function During(s Stay): Interval[s.from1, s.from1 + 1 day]\n\
         define function Window(d Date): Interval[d, d + 7 days]\n\
         define S: Stay { from1: @2021-01-01 }\ndefine D: @2021-01-05\n\
         define Offset: S 1 day before D\n\
         define Within: D within 2 days of S\n\
         define Promoted: D on or before S\n\
         define Both: S on or before S\n\
         define Width: width of Interval[1, 2]\n\
         define In: D during S\n\
         define Start: start of D",
    ));
    let during = call("During", &reference("S"));
    let offset = expression(&elm, "Offset");
    assert_eq!(offset["operand"][0]["type"], "End");
    assert_eq!(offset["operand"][0]["operand"], during);
    assert_eq!(offset["operand"][1]["operand"][0], reference("D"));
    let within = expression(&elm, "Within").to_string();
    assert!(within.contains("During") && !within.contains("Window"));
    // The Date is promoted, which needs no conversion.
    let promoted = expression(&elm, "Promoted");
    assert_eq!(promoted["operand"][0]["type"], "If");
    assert_eq!(promoted["operand"][1], during);
    assert_eq!(expression(&elm, "Both")["operand"], json!([during, during]));
    assert_eq!(expression(&elm, "In")["type"], "In");
    // Nothing else could give this a meaning.
    let window = call("Window", &reference("D"));
    assert_eq!(expression(&elm, "Start")["operand"], window);
}

// A type that could be a point or an interval by a conversion is a point, the cheaper target.
#[test]
fn a_point_conversion_is_before_an_interval_one() {
    let elm = json_of(&run(
        &[],
        "library Root\ndefine type T { d Date }\n\
         define implicit conversion from T to Interval<Date> using I\n\
         define implicit conversion from T to Date using P\n\
         define function I(t T): Interval[t.d, t.d]\ndefine function P(t T): t.d\n\
         define V: T { d: @2021-01-01 }\ndefine D: @2021-01-02\n\
         define Offset: V 1 day before D\ndefine Promoted: V on or before D",
    ));
    let point = call("P", &reference("V"));
    assert_eq!(expression(&elm, "Offset")["operand"][0], point);
    assert_eq!(expression(&elm, "Promoted")["operand"][0], point);
}

// spec: 03-developersguide#conversion-precedence
#[test]
fn a_choice_takes_the_cheapest_alternative() {
    let head = "library Root\ndefine type A { x Integer }\ndefine type T { x Integer }\n\
                define function Wrap(i Integer): T { x: i }\n\
                define function WrapA(i Integer): A { x: i }\n\
                define function Day(i Integer): @2021-01-01\n\
                define ToT: 1\n";
    let to_t = "define implicit conversion from Integer to T using Wrap\n";
    let to_a = "define implicit conversion from Integer to A using WrapA\n";
    let to_date = "define implicit conversion from Integer to Date using Day\n";
    let wanted = |conversions: &str, choice: &str| {
        let text =
            format!("{head}{conversions}define function Want(v {choice}): 1\ndefine X: Want(1)");
        let elm = json_of(&run(&[], &text));
        let operand = expression(&elm, "X")["operand"][0].clone();
        let name = operand["name"].as_str().or(operand["type"].as_str());
        name.expect("a conversion").to_owned()
    };
    // System's is before any that is declared, wherever the types sort.
    for conversions in ["", to_t, &format!("{to_t}{to_a}{to_date}")] {
        assert_eq!(wanted(conversions, "Choice<T, Decimal>"), "ToDecimal");
        assert_eq!(wanted(conversions, "Choice<A, Decimal, T>"), "ToDecimal");
    }
    // Then a simple type is before a class.
    assert_eq!(wanted(to_t, "Choice<T, String>"), "Wrap");
    let both = format!("{to_a}{to_date}");
    assert_eq!(wanted(&both, "Choice<A, Date>"), "Day");
    // Only a class ranks lower, and of the others a simple type is before a list.
    let to_list = format!(
        "{to_t}define implicit conversion from Integer to List<A> using Many\n\
         define function Many(i Integer): {{ A {{ x: i }} }}\n"
    );
    assert_eq!(wanted(&to_list, "Choice<List<A>, T>"), "Many");
    let to_list = format!("{to_list}{to_date}");
    assert_eq!(wanted(&to_list, "Choice<List<A>, Date>"), "Day");
}

#[test]
fn a_tie_between_alternatives_of_a_choice_is_ambiguous() {
    let conversions = [
        "define implicit conversion from Integer to A using ToA\n",
        "define implicit conversion from Integer to T using ToT\n",
    ];
    let types = "library Root\ndefine type A { x Integer }\ndefine type T { x Integer }\n\
                 define function ToA(i Integer): A { x: i }\n\
                 define function ToT(i Integer): T { x: i }\n\
                 define function Want(v Choice<A, T>): 1\n\
                 define function WantAll(v List<Choice<A, T>>): 1\n";
    let ambiguous = Code::AmbiguousConversion;
    for order in [[0, 1], [1, 0]] {
        let head = format!("{types}{}{}", conversions[order[0]], conversions[order[1]]);
        for (body, at) in [
            ("define X: Want(41)", "41"),
            ("define X: WantAll({ 41 })", "{ 41 }"),
            ("define X: List<Choice<A, T>> { 41 }", "41"),
            ("define X: convert 41 to Choice<A, T>", "41"),
        ] {
            let compilation = rejects(&format!("{head}{body}"), &[(ambiguous, at)]);
            assert_eq!(
                compilation.diagnostics[0].notes,
                [
                    "it converts to Root.A",
                    "it converts to Root.T",
                    "use `convert` to choose one"
                ]
            );
        }
        // As the note says.
        let elm = json_of(&run(&[], &format!("{head}define X: Want(convert 41 to T)")));
        assert_eq!(
            expression(&elm, "X")["operand"][0]["operand"]["name"],
            "ToT"
        );
    }
}

// Tuple types with their elements in another order are one type.
#[test]
fn a_tuple_target_matches_in_any_order() {
    let head = "library Root\ndefine type T { x Integer }\n\
                define implicit conversion from T to Tuple { a Integer, b String } using F\n\
                define function F(t T): Tuple { a: t.x, b: 'b' }\n\
                define V: T { x: 1 }\n";
    let called = call("F", &reference("V"));
    let elm = json_of(&run(
        &[],
        &format!(
            "{head}define function Want(v Tuple {{ b String, a Integer }}): v.a\n\
             define function WantAll(v List<Tuple {{ b String, a Integer }}>): 1\n\
             define function WantSome(v Choice<Date, Tuple {{ b String, a Integer }}>): 1\n\
             define X: Want(V)\ndefine All: WantAll({{ V }})\ndefine Some: WantSome(V)\n\
             define Written: convert V to Tuple {{ b String, a Integer }}\n\
             define Element: List<Tuple {{ b String, a Integer }}> {{ V }}"
        ),
    ));
    assert_eq!(expression(&elm, "X"), call("Want", &called));
    assert_eq!(expression(&elm, "Written"), called);
    assert_eq!(expression(&elm, "Element")["element"], json!([called]));
    assert!(expression(&elm, "All").to_string().contains("\"F\""));
    assert!(expression(&elm, "Some").to_string().contains("\"F\""));
    // The note about an explicit conversion finds it in any order too.
    let explicit = head.replace("implicit", "explicit");
    let compilation = rejects(
        &format!("{explicit}define X: List<Tuple {{ b String, a Integer }}> {{ V }}"),
        &[(Code::TypeMismatch, "V")],
    );
    has_note(&compilation, "is explicit; write");
}

// A call by name tries the Library's own functions before System's, and a fluent one before both,
// but only a call that needs no declared conversion.
#[test]
fn a_system_function_is_before_a_local_one_that_needs_a_declared_conversion() {
    let elm = json_of(&run(
        &[],
        "library Root\ndefine type T { x Integer }\n\
         define implicit conversion from Integer to T using Wrap\n\
         define implicit conversion from Date to T using OfDate\n\
         define function Wrap(i Integer): T { x: i }\n\
         define function OfDate(d Date): T { x: 1 }\n\
         define function ToString(t T): 'a T'\n\
         define function Length(t T): 1\n\
         define X: ToString(1)\ndefine Y: Length(@2021-01-01)",
    ));
    assert_eq!(expression(&elm, "X")["type"], "ToString");
    let day = expression(&elm, "Y");
    assert_eq!(
        (&day["name"], &day["operand"][0]["name"]),
        (&json!("Length"), &json!("OfDate"))
    );
}

// The ELM of a sort has no place for the conversion of what it compares.
#[test]
fn a_conversion_gives_no_order_to_sort_by() {
    let head = "library Root\ndefine type T { x Integer }\n\
                define implicit conversion from T to Integer using F\n\
                define function F(t T): t.x\ndefine L: { T { x: 1 } }\n";
    rejects(
        &format!("{head}define X: (L) V sort asc"),
        &[(Code::TypeMismatch, "asc")],
    );
    json_of(&run(&[], &format!("{head}define X: (L) V sort by x")));
}

// The function.

#[test]
fn the_function_takes_the_source_type_and_returns_the_target() {
    let library = |from: &str, to: &str, functions: &str| {
        format!(
            "library Root\ndefine type B {{ x Integer }}\ndefine type T extends B {{ y Integer }}\n\
             define implicit conversion from {from} to {to} using F\n{functions}"
        )
    };
    // One for a supertype, a subtype as the result, and one of several overloads.
    for (from, to, functions) in [
        ("T", "Integer", "define function F(b B): b.x"),
        (
            "Integer",
            "B",
            "define function F(i Integer): T { x: i, y: i }",
        ),
        (
            "T",
            "Integer",
            "define function F(b B): 'no'\ndefine function F(t T): 1\ndefine function F(i String): 'no'",
        ),
        (
            "T",
            "Integer",
            "define function F(t T, i Integer): 'no'\ndefine function F(b B): 1",
        ),
        ("T", "Integer", "define fluent function F(t T): 1"),
        (
            "T",
            "Integer",
            "define function F(t T) returns Integer: external",
        ),
        ("T", "Integer", "define private function F(t T): 1"),
    ] {
        let mut text = library(from, to, functions);
        if functions.contains("private") {
            text = text.replace("define implicit", "define private implicit");
        }
        json_of(&run(&[], &text));
    }
    // It never takes a value that would need another conversion.
    let no_match = Code::NoMatchingOverload;
    for (from, to, functions, expected) in [
        ("T", "Integer", "define G: 1", (Code::UnresolvedName, "F")),
        ("T", "Integer", "define F: 1", (Code::UnresolvedName, "F")),
        ("T", "Integer", "define function F(): 1", (no_match, "F")),
        (
            "T",
            "Integer",
            "define function F(t T, u T): 1",
            (no_match, "F"),
        ),
        ("B", "Integer", "define function F(t T): 1", (no_match, "F")),
        (
            "Integer",
            "B",
            "define function F(d Decimal): B { x: 1 }",
            (no_match, "F"),
        ),
        (
            "T",
            "Integer",
            "define function F(t T): 1.0",
            (Code::TypeMismatch, "F"),
        ),
        (
            "Integer",
            "T",
            "define function F(i Integer): B { x: i }",
            (Code::TypeMismatch, "F"),
        ),
        (
            "Integer",
            "B",
            "define function F(i Integer): null",
            (Code::TypeMismatch, "F"),
        ),
        (
            "T",
            "Integer",
            "define function F(t T) returns String: external",
            (Code::TypeMismatch, "F"),
        ),
        (
            "T",
            "Integer",
            "define private function F(t T): 1",
            (Code::PrivateAccess, "F"),
        ),
        ("Nope", "Integer", "", (Code::UnresolvedName, "Nope")),
        ("T", "Nope", "", (Code::UnresolvedName, "Nope")),
    ] {
        rejects(&library(from, to, functions), &[expected]);
    }
    // Two supertypes that fit equally well.
    rejects(
        "library Root\n\
         define implicit conversion from Choice<Integer, String> to Date using F\n\
         define function F(c Choice<Integer, String, Date>): Today()\n\
         define function F(c Choice<Integer, String, Time>): Today()",
        &[(Code::AmbiguousCall, "F")],
    );
}

// A failed declaration does not add errors at its uses.
#[test]
fn a_failed_conversion_is_reported_once() {
    rejects(
        "library Root\ndefine type T { x Integer }\n\
         define implicit conversion from T to Integer using Nope\n\
         define explicit conversion from T to String using Bad\n\
         define function Bad(t T): Missing\n\
         define V: T { x: 1 }\ndefine X: V + 1\ndefine Y: convert V to String",
        &[
            (Code::UnresolvedName, "Nope"),
            (Code::UnresolvedName, "Missing"),
        ],
    );
}

#[test]
fn a_system_function_is_not_supported() {
    for name in ["ToString", "System.ToString"] {
        rejects(
            &format!(
                "library Root\ndefine type T {{ x Integer }}\n\
                 define implicit conversion from T to String using {name}"
            ),
            &[(Code::Unsupported, name)],
        );
    }
}

// spec: 03-developersguide#conversion-precedence
#[test]
fn a_conversion_that_competes_with_system_is_reported() {
    let ambiguous = Code::AmbiguousConversion;
    let redundant = Code::ConversionRedundant;
    for (types, code) in [
        ("Integer to Decimal", ambiguous),
        ("Integer to String", ambiguous),
        ("Code to Concept", ambiguous),
        ("List<Integer> to List<Decimal>", ambiguous),
        ("Integer to Integer", redundant),
        ("T to T", redundant),
        ("T to B", redundant),
        ("T to Any", redundant),
        ("List<T> to List<B>", redundant),
        ("Integer to Choice<Integer, String>", redundant),
        ("Any to T", redundant),
    ] {
        for mode in ["implicit", "explicit"] {
            rejects(
                &format!(
                    "library Root\ndefine type B {{ x Integer }}\n\
                     define type T extends B {{ y Integer }}\n\
                     define {mode} conversion from {types} using F\ndefine function F(a Any): null"
                ),
                &[(code, types)],
            );
        }
    }
    // To a subtype, or between System types that nothing converts, there is none yet.
    let elm = json_of(&run(
        &[],
        "library Root\ndefine type B { x Integer }\ndefine type T extends B { y Integer }\n\
         define explicit conversion from B to T using Down\n\
         define implicit conversion from Time to Integer using Hour\n\
         define function Down(b B): T { x: b.x, y: 0 }\n\
         define function Hour(t Time): hour from t\n\
         define X: convert B { x: 1 } to T\ndefine Y: @T10:00 * 2",
    ));
    assert_eq!(expression(&elm, "X")["name"], "Down");
    assert_eq!(expression(&elm, "Y")["operand"][0]["name"], "Hour");
}

#[test]
fn two_conversions_between_the_same_types_are_ambiguous() {
    let head = "library Root\ndefine type T { x Integer }\n\
                define function F(t T): 1\ndefine function G(t T): 2\n\
                define V: T { x: 1 }\ndefine X: V + 1\n";
    let first = "define implicit conversion from T to Integer using F";
    let ambiguous = Code::AmbiguousConversion;
    for second in [
        "define implicit conversion from T to Integer using G",
        "define explicit conversion from T to Integer using G",
        "define private implicit conversion from Root.T to System.Integer using G",
    ] {
        let compilation = rejects(&format!("{head}{first}\n{second}"), &[(ambiguous, second)]);
        let label = &compilation.diagnostics[0].labels[0];
        assert_eq!(&format!("{head}{first}")[label.span.range()], first);
    }
    // The same function makes the same conversion, implicit if either says so.
    for modes in [["implicit", "explicit"], ["explicit", "implicit"]] {
        let [a, b] =
            modes.map(|mode| format!("define {mode} conversion from T to Integer using F\n"));
        json_of(&run(&[], &format!("{head}{a}{b}")));
    }
}

#[test]
fn a_model_infos_conversion_is_not_redefined() {
    let head = "library Root\nusing FHIR version '4.0.1'\n\
                include FHIRHelpers version '4.0.1' called FH\n";
    // The example of 03-developersguide#defining-conversions repeats what the Model Info has.
    let same = "define implicit conversion from FHIR.Period to Interval<System.DateTime> \
                using FH.ToInterval";
    let uses = "\ndefine P: FHIR.Period { start: @2020-01-01T00:00:00.0 }\ndefine X: start of P";
    let elm = json_of(&run(&[], &format!("{head}{same}{uses}")));
    assert_eq!(
        conversion_defs(&elm),
        [json!({
            "type": "ConversionInfoDef",
            "fromTypeSpecifier": named("{http://hl7.org/fhir}Period"),
            "toTypeSpecifier": {
                "type": "IntervalTypeSpecifier", "pointType": named(&system("DateTime")),
            },
            "functionName": "FHIRHelpers.ToInterval",
        })]
    );
    assert_eq!(
        expression(&elm, "X")["operand"],
        call_in("FH", "ToInterval", &reference("P"))
    );
    for mode in ["implicit", "explicit"] {
        let other =
            format!("define {mode} conversion from FHIR.string to System.String using Mine");
        rejects(
            &format!("{head}{other}\ndefine function Mine(s FHIR.string): 'mine'"),
            &[(Code::AmbiguousConversion, &other)],
        );
    }
}

// Cycles and depth.

#[test]
fn a_function_that_needs_its_own_conversion_is_a_cycle() {
    let compilation = rejects(
        "library Root\ndefine type T { x Integer }\n\
         define implicit conversion from T to Integer using F\n\
         define function F(t T): t + 1\ndefine X: T { x: 1 } + 1",
        &[(Code::CircularReference, "t")],
    );
    has_note(&compilation, "this value needs the conversion");
    // Through another function, and through each other's conversions.
    for text in [
        "library Root\ndefine type T { x Integer }\n\
         define implicit conversion from T to Integer using F\n\
         define function F(t T): G(t)\ndefine function G(t T): t + 1",
        "library Root\ndefine type T { x Integer }\ndefine type U { x Integer }\n\
         define implicit conversion from T to Integer using F\n\
         define implicit conversion from U to Integer using G\n\
         define function F(t T): U { x: t.x } + 1\n\
         define function G(u U): T { x: u.x } + 1",
    ] {
        let compilation = run(&[], text);
        assert!(compilation.elm.is_none());
        let codes: Vec<Code> = compilation.diagnostics.iter().map(|d| d.code).collect();
        assert_eq!(codes, [Code::CircularReference], "{compilation:#?}");
    }
    // Conversions there and back are none.
    json_of(&run(
        &[],
        "library Root\ndefine type T { x Integer }\ndefine type U { x Integer }\n\
         define implicit conversion from T to U using F\n\
         define implicit conversion from U to T using G\n\
         define function F(t T): U { x: t.x }\ndefine function G(u U): T { x: u.x }\n\
         define function Want(t T): t.x\ndefine X: Want(U { x: 1 })",
    ));
}

#[test]
fn a_long_chain_of_conversions_does_not_overflow_the_stack() {
    use std::fmt::Write as _;
    // Each function needs the conversion of the next, and the last that of `T{end}`.
    let chain = |end: usize| {
        let mut text = String::from("library Root\ndefine type T2000 { x Integer }\n");
        for n in 0..2000 {
            let next = if n == 1999 { end } else { n + 1 };
            write!(
                text,
                "define type T{n} {{ x Integer }}\n\
                 define implicit conversion from T{n} to Integer using F{n}\n\
                 define function F{n}(t T{n}): T{next} {{ x: 1 }} + 1\n"
            )
            .expect("a String");
        }
        text + "define implicit conversion from T2000 to Integer using F2000\n\
                define function F2000(t T2000): t.x\n"
    };
    // A 1 MiB stack is Rust's `wasm32` default (ADR 0009).
    let compile = |text: String| {
        let thread = std::thread::Builder::new().stack_size(1 << 20);
        let compiling = thread.spawn(move || run(&[], &text)).expect("a thread");
        compiling.join().expect("no overflow")
    };
    json_of(&compile(chain(2000)));
    let codes = |compilation: &Compilation| -> Vec<Code> {
        compilation.diagnostics.iter().map(|d| d.code).collect()
    };
    assert_eq!(codes(&compile(chain(0))), [Code::CircularReference]);
}

// Included Libraries.

const MODEL: &str = "\
library Model version '1'
define type Dose { amount Decimal }
define implicit conversion from Dose to Quantity using ToMg
define explicit conversion from Dose to String using Show
define private implicit conversion from Dose to Boolean using Given
define function ToMg(dose Dose): Quantity { value: dose.amount, unit: 'mg' }
define function Show(dose Dose): 'a dose'
define private function Given(dose Dose): true
define Own: if Dose { amount: 1.0 } then 1 else 2
define D: Dose { amount: 1.0 }
";

// spec: 03-developersguide#defining-models
#[test]
fn an_included_library_brings_its_public_conversions() {
    let model = [("Model", MODEL)];
    let head = "library Root\ninclude Model called M\n";
    let elm = json_of(&run(
        &model,
        &format!("{head}define X: M.D < 5 'mg'\ndefine Y: convert M.D to String"),
    ));
    let d = json!({ "type": "ExpressionRef", "libraryName": "M", "name": "D" });
    assert_eq!(
        expression(&elm, "X")["operand"][0],
        call_in("M", "ToMg", &d)
    );
    assert_eq!(expression(&elm, "Y"), call_in("M", "Show", &d));
    // They are declared there, not here.
    assert_eq!(conversion_defs(&elm), [] as [Value; 0]);

    let text = format!("{head}define X: Length(M.D)");
    let compilation = rejects_with(&model, &text, &[(Code::NoMatchingOverload, "Length(M.D)")]);
    has_note(&compilation, "is explicit; write");
    for (body, at) in [
        ("define X: if M.D then 1 else 2", "M.D"),
        ("define X: convert M.D to Boolean", "convert M.D to Boolean"),
    ] {
        let text = format!("{head}{body}");
        let compilation = rejects_with(&model, &text, &[(Code::TypeMismatch, at)]);
        has_note(
            &compilation,
            "the conversion from Model.Dose to Boolean is private to `M`",
        );
    }
}

// spec: 03-developersguide#defining-contexts: inclusion is not transitive
#[test]
fn a_conversion_needs_a_direct_include() {
    let between = "library Between\ninclude Model called M\ndefine D: M.D";
    let libraries = [("Model", MODEL), ("Between", between)];
    let text = "library Root\ninclude Between called B\ndefine X: B.D < 5 'mg'";
    rejects_with(
        &libraries,
        text,
        &[(Code::NoMatchingOverload, "B.D < 5 'mg'")],
    );
    let text = "library Root\ninclude Between called B\ninclude Model called Other\n\
                define X: B.D < 5 'mg'";
    let elm = json_of(&run(&libraries, text));
    assert_eq!(expression(&elm, "X")["operand"][0]["libraryName"], "Other");
}

#[test]
fn a_conversion_may_use_a_function_of_an_included_library() {
    let head = "library Root\nusing FHIR version '4.0.1'\n\
                include FHIRHelpers version '4.0.1' called FH\n";
    let declaration = "define implicit conversion from FHIR.Coding to Code using FH.ToCode\n";
    let uses = "define C: FHIR.Coding { code: 'a' }\ndefine X: C ~ Code { code: 'a' }";
    let elm = json_of(&run(&[], &format!("{head}{declaration}{uses}")));
    // ELM names the Library, not its local name, as a Model Info does.
    assert_eq!(
        conversion_defs(&elm)[0]["functionName"],
        "FHIRHelpers.ToCode"
    );
    assert_eq!(
        expression(&elm, "X")["operand"][0],
        call_in("FH", "ToCode", &reference("C"))
    );
    for (function, code, at) in [
        ("FH.Nope", Code::UnresolvedName, "FH.Nope"),
        ("Nope.ToCode", Code::UnresolvedName, "Nope"),
        ("FH.ToString", Code::NoMatchingOverload, "FH.ToString"),
        ("Org.FH.ToCode", Code::Unsupported, "Org.FH.ToCode"),
    ] {
        let declaration = declaration.replace("FH.ToCode", function);
        rejects(&format!("{head}{declaration}"), &[(code, at)]);
    }
    rejects(
        &format!("{head}define implicit conversion from FHIR.Coding to String using FH.ToCode"),
        &[(Code::TypeMismatch, "FH.ToCode")],
    );
    rejects_with(
        &[("Model", MODEL)],
        "library Root\ninclude Model called M\n\
         define implicit conversion from M.Dose to Date using M.Given",
        &[(Code::PrivateAccess, "Given")],
    );
}

#[test]
fn an_included_conversion_may_need_a_third_library() {
    let mapping = "library Mapping\nusing FHIR version '4.0.1'\n\
                   include FHIRHelpers version '4.0.1' called FH\n\
                   define implicit conversion from FHIR.Coding to Code using FH.ToCode";
    let libraries = [("Mapping", mapping)];
    let head = "library Root\nusing FHIR version '4.0.1'\ninclude Mapping\n";
    let uses = "define C: FHIR.Coding { code: 'a' }\ndefine X: C ~ Code { code: 'a' }";
    let compilation = rejects_with(
        &libraries,
        &format!("{head}{uses}"),
        &[(Code::ConversionUnavailable, "C")],
    );
    has_note(&compilation, "add an `include` of the same `FHIRHelpers`");
    let text = format!("{head}include FHIRHelpers version '4.0.1' called Mine\n{uses}");
    let elm = json_of(&run(&libraries, &text));
    assert_eq!(
        expression(&elm, "X")["operand"][0],
        call_in("Mine", "ToCode", &reference("C"))
    );
}

#[test]
fn conversions_of_two_libraries_may_clash() {
    let bridge = |name: &str, function: &str| {
        format!(
            "library {name}\ninclude Model called M\n\
             define implicit conversion from M.Dose to Date using {function}\n\
             define function {function}(dose M.Dose): Today()"
        )
    };
    let (a, b) = (bridge("A", "F"), bridge("B", "F"));
    let libraries = [("Model", MODEL), ("A", a.as_str()), ("B", b.as_str())];
    let ambiguous = Code::AmbiguousConversion;
    for [first, second] in [["A", "B"], ["B", "A"]] {
        let second = format!("include {second}");
        let compilation = rejects_with(
            &libraries,
            &format!("library Root\ninclude {first}\n{second}"),
            &[(ambiguous, &second)],
        );
        assert_eq!(compilation.diagnostics[0].labels.len(), 1);
    }
    // The Library's own declaration is what it can change.
    let own = "define implicit conversion from M.Dose to Date using Mine";
    rejects_with(
        &libraries,
        &format!(
            "library Root\ninclude A\ninclude Model called M\n{own}\n\
             define function Mine(dose M.Dose): Today()"
        ),
        &[(ambiguous, own)],
    );
    // One Library by two names has the same conversions.
    json_of(&run(
        &libraries,
        "library Root\ninclude A called A1\ninclude A called A2\ninclude Model called M\n\
         define X: M.D before Today()",
    ));
}

// Syntax.

#[test]
fn syntax_errors_stay_in_their_declaration() {
    let unexpected = Code::UnexpectedToken;
    let types = "library Root define type T { x Integer }\n";
    let rest = "\ndefine Z: Nope";
    for (declaration, at) in [
        ("define implicit from T to Integer using F", "from"),
        ("define conversion from T to Integer using F", "conversion"),
        ("define implicit conversion T to Integer using F", "T"),
        ("define implicit conversion from T using F", "using"),
        ("define implicit conversion from T to Integer", "define"),
        (
            "define implicit conversion from T to Integer using F(T)",
            "(",
        ),
        (
            "define implicit conversion from T to System.Interval<Integer> using F",
            "Interval",
        ),
    ] {
        let text = format!("{types}{declaration}{rest}");
        rejects(&text, &[(unexpected, at), (Code::UnresolvedName, "Nope")]);
    }
}

/// The names of the definitions in `elm` that are not functions.
fn definitions(elm: &Value) -> Vec<&str> {
    let defs = elm["library"]["statements"]["def"].as_array();
    let defs = defs.into_iter().flatten();
    defs.filter(|def| def["type"] != "FunctionDef")
        .filter_map(|def| def["name"].as_str())
        .collect()
}

#[test]
fn a_missing_function_name_keeps_the_next_declaration() {
    let start = "library Root define type T { x Integer }\n\
                 define implicit conversion from T to Integer using";
    // Each next declaration, and what is wrong with the name.
    for (next, at) in [
        ("define Good: 1", "define"),
        ("define private Good: 1", "define"),
        ("define \"Good\": 1", "define"),
        ("define function Good(): 1", "define"),
        ("define fluent function Good(t T): 1", "define"),
        ("define type Good { x Integer }", "define"),
        (
            "define explicit conversion from T to String using Nope",
            "define",
        ),
        ("parameter Good Integer", "parameter"),
        ("valueset \"Good\": 'x'", "valueset"),
        ("codesystem \"Good\": 'x'", "codesystem"),
        ("context Patient", "context"),
    ] {
        for (space, qualifier) in [("\n", ""), (" ", ""), ("\n", "L.")] {
            let text = format!("{start} {qualifier}{space}{next}\ndefine X: Missing");
            let mut expected = vec![(Code::UnexpectedToken, at)];
            // It still comes too late, after a `define`.
            if ["parameter", "valueset", "codesystem"].contains(&at) {
                expected.push((Code::UnexpectedToken, at));
            }
            if next.contains("Nope") {
                expected.push((Code::UnresolvedName, "Nope"));
            }
            if next.contains("Patient") {
                expected.push((Code::UnresolvedName, "Patient"));
            }
            expected.push((Code::UnresolvedName, "Missing"));
            rejects(&text, &expected);
        }
    }
    // The next declaration is kept, so a reference to it resolves.
    rejects(
        &format!("{start}\ndefine Good: 1\ndefine X: Good"),
        &[(Code::UnexpectedToken, "define")],
    );
    let compilation = rejects(start, &[(Code::UnexpectedToken, "")]);
    assert_eq!(
        compilation.diagnostics[0].message,
        "expected a function name, found the end of the Library"
    );
}

#[test]
fn a_function_may_have_the_name_of_a_keyword() {
    for (declared, used) in [
        ("\"define\"", "\"define\""),
        ("\"define\"", "define"),
        ("define", "define"),
        ("\"context\"", "context"),
        ("\"code\"", "code"),
    ] {
        let elm = json_of(&run(
            &[],
            &format!(
                "library Root define type T {{ x Integer }}\n\
                 define function {declared}(t T): t.x\n\
                 define implicit conversion from T to Integer using {used}\n\
                 define X: 1\ndefine Y: X"
            ),
        ));
        assert_eq!(definitions(&elm), ["X", "Y"]);
        let name = declared.trim_matches('"');
        let function = format!("Root.{name}");
        assert_eq!(conversion_defs(&elm)[0]["functionName"], function);
        // At the end of the Library too.
        json_of(&run(
            &[],
            &format!(
                "library Root define type T {{ x Integer }}\n\
                 define function {declared}(t T): t.x\n\
                 define implicit conversion from T to Integer using {used}"
            ),
        ));
    }
}

#[test]
fn the_words_are_still_names() {
    let words = "define implicit: 1\ndefine explicit: implicit\ndefine conversion: explicit\n\
                 define X: Tuple { implicit: 1, conversion: 2 }.conversion";
    let cache = Cache::new(options(LanguageVersion::V1_5));
    json_of(&run_on(&cache, &[], &format!("library Root\n{words}")));
    // They are keywords of 2.0, where they need quotes.
    let elm = json_of(&run(
        &[],
        "library Root\ndefine type \"implicit\" { \"conversion\" Integer }\n\
         define explicit conversion from \"implicit\" to Integer using \"conversion\"\n\
         define function \"conversion\"(x \"implicit\"): x.\"conversion\"\n\
         define \"explicit\": convert \"implicit\" { \"conversion\": 1 } to Integer",
    ));
    assert_eq!(expression(&elm, "explicit")["name"], "conversion");
    let compilation = rejects(
        "library Root\ndefine implicit: 1",
        &[(Code::UnexpectedToken, "implicit")],
    );
    has_note(&compilation, "quote it to use it as a name");
    // The hint would mislead where a conversion was meant.
    let compilation = rejects(
        "library Root\ndefine implicit conversion Integer to Date using F",
        &[(Code::UnexpectedToken, "Integer")],
    );
    assert_eq!(compilation.diagnostics[0].notes, [] as [String; 0]);
}

#[test]
fn one_point_five_reports_the_version() {
    let cache = Cache::new(options(LanguageVersion::V1_5));
    let text = "library Root using FHIR version '4.0.1'\n\
                include FHIRHelpers version '4.0.1' called FH\n\
                define public explicit conversion from FHIR.Coding to Code using FH.ToCode\n\
                define X: 1 + 'a'";
    let compilation = run_on(&cache, &[], text);
    assert_eq!(
        found(text, &compilation.diagnostics),
        [
            (Code::LanguageVersionRequired, "conversion"),
            (Code::NoMatchingOverload, "1 + 'a'"),
        ]
    );
}

#[test]
fn a_library_without_conversions_is_unchanged_by_an_unused_include() {
    let text = |include: &str| {
        format!("library Root\n{include}define X: 1 + 2.0\ndefine Y: 'a' & 'b'\ndefine Z: {{ 1 }}")
    };
    let elm = |text: &str| {
        let mut elm = json_of(&run(&[("Model", MODEL)], text));
        elm["library"]["statements"].take()
    };
    let with = elm(&text("include Model called M\n"));
    let without = elm(&text(""));
    assert_eq!(semantic(&with), semantic(&without));
}

// Cache and determinism.

/// What a host sees of a compile: its Diagnostics and its ELM.
fn outcome(compilation: &Compilation) -> (Vec<Diagnostic>, Option<String>) {
    (
        compilation.diagnostics.clone(),
        compilation.elm.as_ref().map(to_json),
    )
}

/// Whether the Libraries of each of `cases` compile the same on one cache, in either order and on
/// many threads, as each does on its own.
#[track_caller]
fn assert_shares(cases: &[(Vec<(&str, &str)>, &str)]) {
    let compile = |cache: &Cache, index: usize| {
        let (libraries, text) = &cases[index];
        outcome(&run_on(cache, libraries, text))
    };
    let fresh: Vec<_> = (0..cases.len())
        .map(|index| compile(&cache(), index))
        .collect();
    for first in 0..cases.len() {
        for second in 0..cases.len() {
            let shared = cache();
            for index in [first, second, first] {
                let shared = compile(&shared, index);
                assert_eq!(shared, fresh[index], "{first} {second} {index}");
            }
        }
    }
    for _ in 0..8 {
        let shared = cache();
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let (compile, shared, fresh) = (&compile, &shared, &fresh);
                scope.spawn(move || {
                    for step in 0..cases.len() {
                        let index = (step + thread) % cases.len();
                        assert_eq!(compile(shared, index), fresh[index], "{index}");
                    }
                });
            }
        });
    }
}

#[test]
fn a_shared_cache_never_gives_another_conversion() {
    let variant = |from: &str, to: &str| MODEL.replacen(from, to, 1);
    let explicit = variant("implicit conversion", "explicit conversion");
    let private = variant("define implicit", "define private implicit");
    let invalid = variant("using ToMg", "using Nope");
    let other = variant("using ToMg", "using ToG") + "define function ToG(d Dose): 1 'g'\n";
    let clashing = MODEL.to_owned()
        + "define implicit conversion from Dose to Quantity using ToG\n\
           define function ToG(d Dose): 1 'g'\n";
    let none = variant(
        "define implicit conversion from Dose to Quantity using ToMg\n",
        "",
    );
    let root = "library Root\ninclude Model called M\ndefine X: M.D < 5 'mg'";
    let with_own = "library Root\ninclude Model called M\n\
                    define implicit conversion from M.Dose to Quantity using Mine\n\
                    define function Mine(d M.Dose): 1 'kg'\ndefine X: M.D < 5 'mg'";
    let ambiguous = "library Root\ninclude Model called M\n\
                     define implicit conversion from M.Dose to Date using D1\n\
                     define function D1(d M.Dose): Today()\n\
                     define function F(d Date): 1\ndefine function F(q Quantity): 2\n\
                     define X: F(M.D)";
    let models = [
        MODEL, &explicit, &private, &invalid, &other, &clashing, &none,
    ];
    // A cache keeps an included Library by its name and version.
    let versions: Vec<(String, String)> = models
        .iter()
        .enumerate()
        .map(|(version, text)| {
            let header = format!("version '{version}'");
            let text = text.replacen("version '1'", &header, 1);
            (format!("Model-{version}"), text)
        })
        .collect();
    let libraries: Vec<_> = versions
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let mut roots = Vec::new();
    for version in 0..versions.len() {
        for text in [root, with_own, ambiguous] {
            let include = format!("Model version '{version}' called M");
            roots.push(text.replacen("Model called M", &include, 1));
        }
    }
    let cases = roots.iter().map(|root| (libraries.clone(), root.as_str()));
    assert_shares(&cases.collect::<Vec<_>>());
}

/// The conversions of the root itself, valid and not.
#[test]
fn a_shared_cache_never_keeps_a_roots_conversions() {
    let texts = [
        ("implicit", "F", "1"),
        ("explicit", "F", "1"),
        ("implicit", "F", "'a'"),
        ("implicit", "F", "t + 1"),
        ("implicit", "Nope", "1"),
        ("private implicit", "F", "2"),
    ]
    .map(|(mode, name, body)| {
        format!(
            "library Root\ndefine type T {{ x Integer }}\n\
             define {mode} conversion from T to Integer using {name}\n\
             define function F(t T): {body}\ndefine X: T {{ x: 1 }} + 1"
        )
    });
    let cases = texts.iter().map(|text| (Vec::new(), text.as_str()));
    assert_shares(&cases.collect::<Vec<_>>());
}

// A conversion by a function of a third Library, each valid, of another type, or in error.
#[test]
fn a_shared_cache_follows_the_function_of_an_include() {
    let sources: Vec<(String, String)> = ["t.x", "'a'", "Nope"]
        .iter()
        .enumerate()
        .flat_map(|(version, result)| {
            let lib = format!(
                "library Lib version '{version}'\ndefine type T {{ x Integer }}\n\
                 define function F(t T): {result}\ndefine V: T {{ x: 1 }}"
            );
            let mapping = format!(
                "library Mapping version '{version}'\ninclude Lib version '{version}'\n\
                 define implicit conversion from Lib.T to Integer using Lib.F\ndefine V: Lib.V"
            );
            [
                (format!("Lib-{version}"), lib),
                (format!("Mapping-{version}"), mapping),
            ]
        })
        .collect();
    let libraries: Vec<_> = sources
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let mut roots = Vec::new();
    for mapping in 0..3 {
        for lib in 0..3 {
            roots.push(format!(
                "library Root\ninclude Mapping version '{mapping}'\n\
                 include Lib version '{lib}'\ndefine X: Mapping.V + 1"
            ));
        }
    }
    let cases = roots.iter().map(|root| (libraries.clone(), root.as_str()));
    assert_shares(&cases.collect::<Vec<_>>());
}

// Many conversions, so that an order by hash would show.
#[test]
fn diagnostics_come_in_source_order() {
    use std::fmt::Write as _;
    let mut text = String::from("library Root\ndefine type T { x Integer }\n");
    let targets = ["Integer", "String", "Date", "Boolean", "Decimal", "Time"];
    for target in targets {
        write!(
            text,
            "define implicit conversion from T to {target} using To{target}\n\
             define function To{target}(t T) returns {target}: external\n\
             define function F(x {target}): 1\n"
        )
        .expect("a String");
    }
    let more = format!("{text}define X: F(T {{ x: 1 }})\ndefine Y: Coalesce(T {{ x: 1 }}, 1)");
    let first = outcome(&run(&[], &more));
    assert!(first.0.iter().any(|d| d.code == Code::AmbiguousCall));
    for warm in ["Time", "Decimal", "Boolean"] {
        let shared = cache();
        run_on(
            &shared,
            &[],
            &format!(
                "library Root define X: List<{warm}> {{}} define Y: Interval<{warm}>[null, null]"
            ),
        );
        assert_eq!(outcome(&run_on(&shared, &[], &more)), first);
    }
}
