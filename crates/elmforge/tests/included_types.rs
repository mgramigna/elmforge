//! Class types that an included Library declares, through the public compile seam (#139).
//!
//! - A Library that declares types is used as a model by including it, never by `using` it (spec:
//!   03-developersguide#model-metadata). So ELM has an `IncludeDef` for it and no `UsingDef`, and a
//!   type is a qualified name in the namespace `<Library>`, whatever the include's local name is.
//! - It is a model for type resolution: its local name qualifies its types, and an unqualified name
//!   is searched for in every model in use (03-developersguide#multiple-data-models).
//! - A private type is only accessible in its own Library (03-developersguide#defining-class-types).
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification.
#![cfg(test)]

use std::cell::RefCell;

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryDependency, LibraryRequest, ModelDependency,
    ModelInfoRequest, Options, Resolver, Severity, Source, compile, scan_dependencies, to_json,
};
use serde_json::{Value, json};

const FHIR: &str = r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" name="FHIR" version="4.0.1"
    url="http://hl7.org/fhir">
  <typeInfo xsi:type="ClassInfo" name="Element" baseType="System.Any">
    <element name="id" elementType="System.String"/>
    <element name="unit" elementType="FHIR.string"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="string" baseType="System.Any">
    <element name="value" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Patient" baseType="FHIR.Element" retrievable="true"/>
  <conversionInfo functionName="FHIRHelpers.ToString" fromType="FHIR.string"
    toType="System.String"/>
</modelInfo>"#;

const HELPERS: &str = "library FHIRHelpers version '4.0.1'\nusing FHIR version '4.0.1'\n\
                       define function ToString(value FHIR.string): value.value";

const MODEL: &str = "\
/*
@publisher: Example
*/
library ClinicalModel version '1.2.0'
using FHIR version '4.0.1'
/*
@label: Given dose
@identifier: http://example.org/Dose
*/
define public type Dose extends FHIR.Element {
  amount Decimal,
  // @prohibited: true
  batch String
}
define type Drip extends Dose { rate Decimal, notes List<Note> }
define private type Note { text String }
define function Twice(dose Dose): dose.amount * 2.0
define function Kind(dose Dose): 'dose'
define function Kind(drip Drip): 'drip'
define Default: Drip { amount: 1.0 }
define Notes: { Note { text: 'a' } }
";

/// Serves the FHIR Model Info and the given Libraries, each by its name and version. A request
/// without a version gets the first. It records what it is asked for.
struct Host<'a> {
    libraries: Vec<(&'a str, &'a str, &'a str)>,
    asked: RefCell<Vec<String>>,
}

impl<'a> Host<'a> {
    fn new(libraries: &[(&'a str, &'a str, &'a str)]) -> Self {
        Self {
            libraries: libraries.to_vec(),
            asked: RefCell::default(),
        }
    }
}

impl Resolver for Host<'_> {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        self.asked
            .borrow_mut()
            .push(format!("using {}", request.name));
        match request.name {
            "FHIR" => {
                let version = request.version.unwrap_or("4.0.1");
                let text = FHIR.replace("4.0.1", version);
                Some(Source::new(format!("FHIR-{version}.xml"), text))
            }
            // Named as the Library `ClinicalModel`, in a namespace of its own.
            "ClinicalModel" => Some(Source::new(
                "ClinicalModel.xml",
                r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1"
                    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" name="ClinicalModel"
                    url="http://example.org/old"><typeInfo xsi:type="ClassInfo" name="Dose"
                    baseType="System.Any"/></modelInfo>"#,
            )),
            _ => None,
        }
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        self.asked
            .borrow_mut()
            .push(format!("include {}", request.name));
        let (name, version, text) = self.libraries.iter().find(|(name, version, _)| {
            *name == request.name && request.version.is_none_or(|asked| asked == *version)
        })?;
        Some(Source::new(format!("{name}-{version}.cql"), *text))
    }
}

fn cache(version: LanguageVersion) -> Cache {
    let mut options = Options::default();
    options.language_version = version;
    Cache::new(options)
}

fn run_on(cache: &Cache, libraries: &[(&str, &str, &str)], text: &str) -> Compilation {
    compile(&Source::new("Root.cql", text), &Host::new(libraries), cache)
}

fn run(libraries: &[(&str, &str, &str)], text: &str) -> Compilation {
    run_on(&cache(LanguageVersion::V2_0), libraries, text)
}

const LIBRARIES: [(&str, &str, &str); 2] = [
    ("ClinicalModel", "1.2.0", MODEL),
    ("FHIRHelpers", "4.0.1", HELPERS),
];

#[track_caller]
fn json_of(compilation: &Compilation) -> Value {
    assert_eq!(compilation.diagnostics, []);
    let elm = compilation.elm.as_ref().expect("ELM without errors");
    serde_json::from_str(&to_json(elm)).expect("ELM JSON")
}

/// The ELM of `body` in a Library that includes the model Library as `CM`.
#[track_caller]
fn elm(body: &str) -> Value {
    let text = format!("library Root\ninclude ClinicalModel called CM\n{body}");
    json_of(&run(&LIBRARIES, &text))
}

/// Each Diagnostic's code, source, and text, where `sources` has the text of each source.
fn found<'a>(sources: &[(&str, &'a str)], compilation: &Compilation) -> Vec<(Code, &'a str)> {
    let diagnostics = compilation.diagnostics.iter();
    diagnostics
        .map(|d| {
            let id = d.span.source.to_string();
            let source = sources.iter().find(|(name, _)| *name == id);
            let (_, text) = source.expect("a Diagnostic in a known source");
            assert_eq!(d.severity, Severity::Error);
            (d.code, &text[d.span.range()])
        })
        .collect()
}

/// Checks that `text` gets exactly these errors, by code and text, and no ELM.
#[track_caller]
fn rejects(libraries: &[(&str, &str, &str)], text: &str, expected: &[(Code, &str)]) -> Compilation {
    let compilation = run(libraries, text);
    assert!(compilation.elm.is_none());
    assert_eq!(
        found(&[("Root.cql", text)], &compilation),
        expected,
        "{:?}",
        compilation.diagnostics
    );
    compilation
}

fn statement<'a>(elm: &'a Value, name: &str) -> &'a Value {
    elm["library"]["statements"]["def"]
        .as_array()
        .and_then(|defs| defs.iter().find(|def| def["name"] == name))
        .expect("a statement of that name")
}

/// `value` without locators, `localId`s, annotations, result types, and empty lists.
fn semantic(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .iter()
            .filter(|(name, value)| {
                let metadata = [
                    "locator",
                    "localId",
                    "annotation",
                    "resultTypeName",
                    "resultTypeSpecifier",
                    "signature",
                ];
                !metadata.contains(&name.as_str()) && **value != json!([])
            })
            .map(|(name, value)| (name.clone(), semantic(value)))
            .collect(),
        Value::Array(items) => items.iter().map(semantic).collect(),
        _ => value.clone(),
    }
}

const SYSTEM: &str = "urn:hl7-org:elm-types:r1";

fn literal(ty: &str, value: &str) -> Value {
    json!({ "type": "Literal", "valueType": format!("{{{SYSTEM}}}{ty}"), "value": value })
}

const CONSUMER: &str = "\
library Consumer version '3'
include ClinicalModel version '1.2.0' called CM
parameter P CM.Drip
define type Bolus extends CM.Dose { drip CM.Drip }
define Made: CM.Drip { id: 'x', amount: 1.0 }
define Id: P.id
define Tested: P is CM.Dose
define Cast: P as CM.Dose
define Doubled: CM.Twice(P)
define KindOf: CM.Kind(P)
define function Own(dose CM.Dose): dose.amount
define Called: Own(P)
define InBolus: Bolus { amount: 2.0, drip: CM.Default }.drip.rate
";

#[test]
fn a_consumer_uses_the_types_of_an_included_library() {
    let host = Host::new(&LIBRARIES);
    let source = Source::new("Consumer.cql", CONSUMER);
    let compilation = compile(&source, &host, &cache(LanguageVersion::V2_0));
    let elm = json_of(&compilation);
    let library = &elm["library"];

    // The model Library is never asked for as a model, and its own model is asked for once.
    assert_eq!(
        *host.asked.borrow(),
        ["include ClinicalModel", "using FHIR"]
    );

    // The consumer names the Library by its identity, and only System as a model.
    assert_eq!(
        library["identifier"],
        json!({ "id": "Consumer", "version": "3" })
    );
    assert_eq!(
        semantic(&library["includes"]),
        json!({ "def": [
            { "localIdentifier": "CM", "path": "ClinicalModel", "version": "1.2.0" },
        ] })
    );
    assert_eq!(
        semantic(&library["usings"]),
        json!({ "def": [{ "localIdentifier": "System", "uri": SYSTEM }] })
    );
    assert_eq!(compilation.unchanged.len(), 1);
    assert_eq!(
        compilation.unchanged[0].id.as_deref(),
        Some("ClinicalModel")
    );
    assert_eq!(compilation.unchanged[0].version.as_deref(), Some("1.2.0"));

    // Names are in the namespace of the Library, not of its local name.
    let dose = json!({ "type": "NamedTypeSpecifier", "name": "{ClinicalModel}Dose" });
    let drip = json!({ "type": "NamedTypeSpecifier", "name": "{ClinicalModel}Drip" });
    let p = json!({ "type": "ParameterRef", "name": "P" });
    let parameter = &library["parameters"]["def"][0];
    assert_eq!(semantic(&parameter["parameterTypeSpecifier"]), drip);
    assert_eq!(parameter["resultTypeName"], "{ClinicalModel}Drip");
    // Only the consumer's own type is in its `infoDefs`.
    assert_eq!(
        semantic(&library["infoDefs"]),
        json!({ "def": [{
            "type": "ClassInfoDef",
            "namespace": "Consumer",
            "name": "Bolus",
            "baseTypeSpecifier": dose,
            "element": [{ "name": "drip", "elementTypeSpecifier": drip }],
        }] })
    );
    for (name, expression) in [
        (
            "Made",
            json!({ "type": "Instance", "classType": "{ClinicalModel}Drip", "element": [
                { "name": "id", "value": literal("String", "x") },
                { "name": "amount", "value": literal("Decimal", "1.0") },
            ] }),
        ),
        (
            "Id",
            json!({ "type": "Property", "path": "id", "source": p }),
        ),
        (
            "Tested",
            json!({ "type": "Is", "operand": p, "isTypeSpecifier": dose }),
        ),
        (
            "Doubled",
            json!({ "type": "FunctionRef", "libraryName": "CM", "name": "Twice", "operand": [p] }),
        ),
        (
            "KindOf",
            json!({ "type": "FunctionRef", "libraryName": "CM", "name": "Kind", "operand": [p] }),
        ),
        (
            "Called",
            json!({ "type": "FunctionRef", "name": "Own", "operand": [p] }),
        ),
    ] {
        let found = semantic(&statement(&elm, name)["expression"]);
        assert_eq!(found, expression, "{name}");
    }
    // The overload of the derived type is the one called.
    let called = &statement(&elm, "KindOf")["expression"]["signature"];
    assert_eq!(called[0]["name"], "{ClinicalModel}Drip");
    let cast = &statement(&elm, "Cast")["expression"];
    assert_eq!(cast["type"], "As");
    assert_eq!(semantic(&cast["asTypeSpecifier"]), dose);
    let own = &statement(&elm, "Own")["operand"][0];
    assert_eq!(semantic(&own["operandTypeSpecifier"]), dose);
    let rate = statement(&elm, "InBolus");
    assert_eq!(rate["resultTypeName"], format!("{{{SYSTEM}}}Decimal"));
}

#[test]
fn elm_without_optional_metadata_keeps_the_qualified_names() {
    let mut plain = Options::default();
    plain.language_version = LanguageVersion::V2_0;
    plain.result_types = false;
    plain.locators = false;
    plain.local_ids = false;
    plain.signatures = false;
    plain.narrative = false;
    let full = json_of(&run(&LIBRARIES, CONSUMER));
    let plain = json_of(&run_on(&Cache::new(plain), &LIBRARIES, CONSUMER));
    assert_eq!(semantic(&plain), semantic(&full));
    assert_eq!(statement(&plain, "Made").get("localId"), None);
    assert_eq!(statement(&plain, "Made").get("resultTypeName"), None);
}

#[test]
fn the_model_library_keeps_its_metadata_and_applies_it_in_a_consumer() {
    let model = json_of(&run(&LIBRARIES, MODEL));
    let library = &model["library"];
    let tag = |name: &str, value: &str| json!({ "name": name, "value": value });
    assert_eq!(
        library["annotation"][0]["t"],
        json!([tag("publisher", "Example")])
    );
    let dose = &library["infoDefs"]["def"][0];
    assert_eq!(dose["namespace"], "ClinicalModel");
    assert_eq!(dose["label"], "Given dose");
    assert_eq!(dose["identifier"], "http://example.org/Dose");
    assert_eq!(dose["element"][1]["prohibited"], true);
    assert_eq!(
        dose["element"][1]["annotation"][0]["t"],
        json!([tag("prohibited", "true")])
    );

    // A label names the type in the consumer too.
    let elm = elm("parameter P CM.\"Given dose\"");
    let parameter = &elm["library"]["parameters"]["def"][0];
    assert_eq!(parameter["resultTypeName"], "{ClinicalModel}Dose");
    // And a prohibited element stays so, in a derived type as well.
    for body in [
        "parameter P CM.Dose define X: P.batch",
        "define X: CM.Drip { batch: 'a' }",
    ] {
        let text = format!("library Root include ClinicalModel called CM {body}");
        rejects(&LIBRARIES, &text, &[(Code::ProhibitedElement, "batch")]);
    }
}

#[test]
fn an_unqualified_name_is_searched_for_in_every_model_in_use() {
    let a = "library A define type Dose { a String } define type Only { a String } \
             define type Quantity { a String }";
    let b = "library B define type Dose { b String } define private type Patient \
             define private type Integer";
    let libraries = [("A", "", a), ("B", "", b)];
    let elm = json_of(&run(
        &libraries,
        "library Root using FHIR include A include B called Second include A called Again\n\
         parameter P1 A.Dose parameter P2 Second.Dose parameter P3 Only parameter P4 Quantity\n\
         parameter P5 System.Quantity parameter P6 Patient parameter P7 Integer\n\
         define X: P1.a + P2.b\n\
         define function F(dose A.Dose): 'a'\n\
         define function F(dose Second.Dose): 'b'\n\
         define Y: F(P2)",
    ));
    let parameters = elm["library"]["parameters"]["def"].as_array();
    let types: Vec<_> = parameters
        .expect("parameters")
        .iter()
        .map(|parameter| parameter["resultTypeName"].as_str().expect("a type"))
        .collect();
    // A type of a model in use hides System's, and a private one hides nothing. Including `A`
    // twice does not make `Only` ambiguous.
    assert_eq!(
        types,
        [
            "{A}Dose",
            "{B}Dose",
            "{A}Only",
            "{A}Quantity",
            "{urn:hl7-org:elm-types:r1}Quantity",
            "{http://hl7.org/fhir}Patient",
            "{urn:hl7-org:elm-types:r1}Integer",
        ]
    );
    let called = &statement(&elm, "Y")["expression"]["signature"];
    assert_eq!(called[0]["name"], "{B}Dose");

    for (text, at, notes) in [
        (
            "library Root include A include B called Second parameter P Dose",
            "Dose",
            ["it may be `A.Dose`", "it may be `Second.Dose`"],
        ),
        (
            "library Root include A define type Only define X: null as Only",
            "Only",
            ["it may be `Root.Only`", "it may be `A.Only`"],
        ),
        // A declared name with a dot, and a type of the Library of that local name.
        (
            "library Root include A define type A.Dose define X: null as A.Dose",
            "A.Dose",
            ["it may be `Root.A.Dose`", "it may be `A.Dose`"],
        ),
    ] {
        let compilation = rejects(&libraries, text, &[(Code::AmbiguousTypeName, at)]);
        let diagnostic = &compilation.diagnostics[0];
        assert_eq!(diagnostic.notes, notes);
        assert_eq!(diagnostic.span.range().end, text.len());
    }
    json_of(&run(
        &libraries,
        "library Root include A parameter P Root.A.Dose define type A.Dose",
    ));
}

#[test]
fn a_private_type_cannot_be_named_by_a_consumer() {
    for (body, at) in [
        ("parameter P CM.Note", "Note"),
        ("parameter P List<Note>", "Note"),
        ("define X: CM.Note { text: 'a' }", "Note"),
        ("define X: CM.Notes[0] is CM.Note", "Note"),
        ("define type T extends CM.Note", "Note"),
        ("define type T { a CM.Note }", "Note"),
        ("define function F(note CM.Note): 1", "Note"),
        ("define X: [CM.Note]", "Note"),
    ] {
        let text = format!("library Root include ClinicalModel called CM {body}");
        let compilation = rejects(&LIBRARIES, &text, &[(Code::PrivateAccess, at)]);
        let start = compilation.diagnostics[0].span.range().start;
        assert_eq!(start, text.rfind(at).expect("in the source"), "{body}");
    }
    // The access level is of the name. A public declaration may have a value of the type, and
    // a consumer may read it, call with it, and compare it.
    let elm = elm("define X: CM.Notes[0].text define Y: CM.Default.notes union CM.Notes");
    let x = statement(&elm, "X");
    assert_eq!(x["resultTypeName"], format!("{{{SYSTEM}}}String"));
    let y = &statement(&elm, "Y")["resultTypeSpecifier"]["elementType"]["name"];
    assert_eq!(y, "{ClinicalModel}Note");
    // A public type has the elements of a private base too.
    let base = "library A define private type Base { a String } define type T extends Base";
    json_of(&run(
        &[("A", "", base)],
        "library Root include A define X: A.T { a: 'x' }.a",
    ));
}

#[test]
fn an_unknown_type_of_an_included_library_is_reported_once() {
    let text = "library Root include ClinicalModel called CM parameter P CM.Nope define X: P.a";
    let compilation = rejects(&LIBRARIES, text, &[(Code::UnresolvedName, "CM.Nope")]);
    let message = &compilation.diagnostics[0].message;
    assert_eq!(message, "no type named `CM.Nope` is declared");
    // Its local name replaces its own.
    rejects(
        &LIBRARIES,
        "library Root include ClinicalModel called CM parameter P ClinicalModel.Dose",
        &[(Code::UnresolvedName, "ClinicalModel")],
    );
    // An include that failed may have had the type.
    rejects(
        &LIBRARIES,
        "library Root include Gone called G parameter P G.Dose parameter Q Dose",
        &[(Code::LibraryNotFound, "include Gone called G")],
    );
    // So may a declaration that failed.
    let failing = "library A define type Dose {} define type B extends Missing";
    let text = "library Root include A parameter P A.Dose parameter Q Dose parameter R A.B";
    let compilation = run(&[("A", "", failing)], text);
    assert_eq!(
        found(&[("Root.cql", text), ("A-.cql", failing)], &compilation),
        [
            (Code::UnexpectedToken, "}"),
            (Code::UnresolvedName, "Missing")
        ]
    );
}

#[test]
fn an_external_model_is_reached_through_the_types_that_extend_it() {
    // Inherited elements need nothing of the consumer.
    let x = statement(&elm("define X: CM.Default.unit"), "X").clone();
    assert_eq!(x["resultTypeName"], "{http://hl7.org/fhir}string");
    // Data model references are not included from referenced Libraries
    // (03-developersguide#data-models-1): to name the model's types, or convert by it, the
    // consumer has its own `using`, as with a Library that has no types.
    let start = "library Root include ClinicalModel called CM include FHIRHelpers\n";
    rejects(
        &LIBRARIES,
        &format!("{start}parameter P FHIR.Element"),
        &[(Code::UnresolvedName, "FHIR")],
    );
    let converts = "define X: StartsWith(CM.Default.unit, 'm')";
    let without = run(&LIBRARIES, &format!("{start}{converts}"));
    assert_eq!(without.diagnostics.len(), 1);
    assert_eq!(without.diagnostics[0].code, Code::NoMatchingOverload);
    let with = format!(
        "library Root using FHIR include ClinicalModel called CM include FHIRHelpers\n{converts}\n\
         define Y: CM.Default is FHIR.Element"
    );
    let elm = json_of(&run(&LIBRARIES, &with));
    let converted = &statement(&elm, "X")["expression"]["operand"][0];
    assert_eq!(converted["name"], "ToString");

    // The consumer's model and the model Library's must be one version, cached or not.
    let other = "library Other using FHIR version '5.0.0' define type T extends FHIR.Element";
    let text = "library Root using FHIR version '4.0.1' include Other parameter P Other.T";
    let libraries = [("Other", "", other)];
    let shared = cache(LanguageVersion::V2_0);
    let conflict = "using FHIR version '5.0.0'";
    let first = run_on(&shared, &libraries, text);
    assert_eq!(
        found(&[("Other-.cql", other)], &first),
        [(Code::ModelVersionConflict, conflict)]
    );
    json_of(&run_on(&shared, &libraries, "library W include Other"));
    let second = run_on(&shared, &libraries, text);
    let codes: Vec<_> = second.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::ModelVersionConflict]);
}

#[test]
fn includes_are_not_transitive() {
    let middle = "library Middle include ClinicalModel called Inner\n\
                  define type Wrapped { dose Inner.Dose }\n\
                  define Made: Wrapped { dose: Inner.Default }\n\
                  define function Amount(dose Inner.Dose): dose.amount";
    let libraries = [LIBRARIES[0], ("Middle", "", middle)];
    // Values of the types flow through.
    let elm = json_of(&run(
        &libraries,
        "library Root include Middle define X: Middle.Made.dose define Y: Middle.Amount(X)",
    ));
    assert_eq!(
        statement(&elm, "X")["resultTypeName"],
        "{ClinicalModel}Dose"
    );
    // The names do not.
    for (ty, at) in [
        ("ClinicalModel.Dose", "ClinicalModel"),
        ("Inner.Dose", "Inner"),
        ("Middle.Dose", "Middle.Dose"),
        ("Middle.Inner.Dose", "Middle.Inner.Dose"),
        ("Dose", "Dose"),
    ] {
        let text = format!("library Root include Middle parameter P {ty}");
        rejects(&libraries, &text, &[(Code::UnresolvedName, at)]);
    }
    // With its own include, the types are the same ones.
    json_of(&run(
        &libraries,
        "library Root include Middle include ClinicalModel version '1.2.0'\n\
         parameter P ClinicalModel.Drip define X: Middle.Amount(P)\n\
         define type Mine extends Middle.Wrapped { more ClinicalModel.Dose }\n\
         define Y: Middle.Amount(Mine { dose: P, more: P }.dose)",
    ));
}

#[test]
fn a_type_that_extends_an_included_one_cannot_redeclare_its_elements() {
    let text = "library Root include ClinicalModel called CM\n\
                define type T extends CM.Drip { amount Decimal }\n\
                define type U extends CM.Drip { unit String }";
    let compilation = rejects(
        &LIBRARIES,
        text,
        &[
            (Code::ElementRedeclared, "amount"),
            (Code::ElementRedeclared, "unit"),
        ],
    );
    // Where an included Library declares one is not known.
    assert_eq!(compilation.diagnostics[0].labels, []);
}

#[test]
fn a_binding_and_a_policy_work_with_included_types() {
    let model = "library Model version '1'\nparameter Usual Dose\n\
                 define type Dose { at DateTime }\n\
                 define Late: Usual.at after @2020-01-01T00:00:00.0";
    let text = "#DefaultComparisonPrecision: 'day' override included libraries\n\
                library Root include Model called M\n\
                bind { Usual: M.Dose { at: @2024-01-01T00:00:00.0 } }\n\
                define X: M.Late";
    let compilation = run(&[("Model", "1", model)], text);
    let elm = json_of(&compilation);
    let bind = &elm["library"]["includes"]["def"][0]["bind"]["element"][0];
    assert_eq!(bind["value"]["classType"], "{Model}Dose");
    // The policy changes the model Library, whose ELM still has its types.
    let included: Value =
        serde_json::from_str(&to_json(&compilation.included[0])).expect("ELM JSON");
    assert_eq!(included["library"]["infoDefs"]["def"][0]["name"], "Dose");
    assert_eq!(
        statement(&included, "Late")["expression"]["precision"],
        "Day"
    );
}

const FIRST: &str = "library Shared version '1' define type Dose { a String } \
                     define Made: Dose { a: 'x' }";
const SECOND: &str = "library Shared version '2' define type Dose { a Integer } \
                      define Made: Dose { a: 1 }";

#[test]
fn two_versions_of_a_model_library_cannot_be_used_together() {
    let uses = "library Uses include Shared version '2' define X: Shared.Made";
    let plain = "library Plain include Shared version '1' define X: Shared.Made.a";
    let libraries = [
        ("Shared", "1", FIRST),
        ("Shared", "2", SECOND),
        ("Uses", "", uses),
        ("Plain", "", plain),
    ];
    for text in [
        "library Root include Shared version '1' called S1 include Shared version '2' called S2",
        "library Root include Shared version '1' called S1 include Uses",
        "library Root include Uses include Shared version '1' called S1",
        "library Root include Plain include Uses",
    ] {
        let second = text.rfind("include").expect("in the source");
        for warm in [false, true] {
            let cache = cache(LanguageVersion::V2_0);
            if warm {
                json_of(&run_on(&cache, &libraries, "library W include Uses"));
                json_of(&run_on(&cache, &libraries, "library W include Plain"));
            }
            let compilation = run_on(&cache, &libraries, text);
            assert_eq!(
                found(&[("Root.cql", text)], &compilation),
                [(Code::ModelVersionConflict, &text[second..])]
            );
            let first = text.find("include").expect("in the source");
            let label = &compilation.diagnostics[0].labels[0];
            assert_eq!(label.span.range(), first..second - 1);
        }
    }
    // A Library that includes another version of itself through one more is the same.
    let own = "library Own version '2' include Back define type T";
    let back = "library Back include Own version '1' define X: 1";
    let old = "library Own version '1' define type T { a String }";
    let libraries = [("Own", "2", own), ("Own", "1", old), ("Back", "", back)];
    let compilation = run(&libraries, "library Root include Own");
    assert_eq!(
        found(&[("Own-2.cql", own)], &compilation),
        [(Code::ModelVersionConflict, "include Back")]
    );
    // So it is when that Library is the root, whatever the cache holds: another version is another
    // Library, not a cycle.
    let clean = run(&libraries, own);
    assert_eq!(
        found(&[("Root.cql", own)], &clean),
        [(Code::ModelVersionConflict, "include Back")]
    );
    let shared = cache(LanguageVersion::V2_0);
    for text in [own, "library W include Back", own] {
        let compilation = run_on(&shared, &libraries, text);
        assert_eq!(outcome(&compilation), outcome(&run(&libraries, text)));
    }
    // One version asked for with and without its number is one Library.
    json_of(&run(
        &[("Shared", "1", FIRST), ("Plain", "", plain)],
        "library Root include Plain include Shared parameter P Shared.Dose define X: P.a + Plain.X",
    ));
}

/// What a host sees of a compile: its Diagnostics and its ELM.
fn outcome(compilation: &Compilation) -> (Vec<elmforge::Diagnostic>, Option<String>) {
    (
        compilation.diagnostics.clone(),
        compilation.elm.as_ref().map(to_json),
    )
}

#[test]
fn a_shared_cache_never_mixes_up_types_of_one_name() {
    let a = "library A define type Dose { v String } define Made: Dose { v: 'x' }";
    let b = "library B define type Dose { v Integer } define Made: Dose { v: 1 }";
    let hidden = "library C define private type Dose { v String }";
    let broken = "library D define type Dose {}";
    let quantity = "library E define type Quantity { v String }";
    let libraries = [
        ("A", "", a),
        ("B", "", b),
        ("C", "", hidden),
        ("D", "", broken),
        ("E", "", quantity),
        ("Shared", "1", FIRST),
        ("Shared", "2", SECOND),
        ("ClinicalModel", "1.2.0", MODEL),
    ];
    // Every root is `Root` and declares the same type `T`, from what its includes and models
    // give for one name.
    let own = "parameter P T define X: P.d.v define type T { d M.Dose }";
    let unqualified = "parameter P T define X: P.d.v define type T { d Dose }";
    let base = "parameter P T define X: P.v define type T extends Dose { e String }";
    let system = "parameter P T define X: P.q define type T { q Quantity }";
    let mut roots = vec![
        format!("using ClinicalModel called M {own}"),
        format!("using ClinicalModel include A {unqualified}"),
        "using ClinicalModel include ClinicalModel called L \
         define X: Tuple { a: null as Choice<ClinicalModel.Dose, L.Dose, Integer> }"
            .to_owned(),
        "include Shared version '1' define type T { d Shared.Dose } define X: T { d: Shared.Made }"
            .to_owned(),
        "include Shared version '2' define type T { d Shared.Dose } define X: T { d: Shared.Made }"
            .to_owned(),
        "include Shared define type T { d Shared.Dose } define X: T { d: Shared.Made }".to_owned(),
        "include A include B define X: { A.Made.v, ToString(B.Made.v) }".to_owned(),
        "include B include A define X: null as Choice<B.Dose, A.Dose>".to_owned(),
        // Here the Library's types are the first of the two models of its name.
        "include ClinicalModel define X: ClinicalModel.Default".to_owned(),
    ];
    for library in ["A", "B", "C", "D", "E", "Gone"] {
        roots.push(format!("include {library} called M {own}"));
        for body in [unqualified, base, system] {
            roots.push(format!("include {library} {body}"));
        }
    }
    let roots: Vec<String> = roots
        .iter()
        .map(|root| format!("library Root {root}"))
        .collect();
    let clean: Vec<_> = roots
        .iter()
        .map(|root| outcome(&run(&libraries, root)))
        .collect();
    let valid = clean.iter().filter(|(_, elm)| elm.is_some()).count();
    assert!(valid > 10 && valid < roots.len(), "{valid}");
    for (first, before) in roots.iter().enumerate() {
        for (second, root) in roots.iter().enumerate() {
            let cache = cache(LanguageVersion::V2_0);
            run_on(&cache, &libraries, before);
            let after = outcome(&run_on(&cache, &libraries, root));
            assert_eq!(after, clean[second], "`{root}` after `{before}` ({first})");
        }
    }
    let shared = cache(LanguageVersion::V2_0);
    for index in (0..roots.len()).chain((0..roots.len()).rev()) {
        let compilation = run_on(&shared, &libraries, &roots[index]);
        assert_eq!(outcome(&compilation), clean[index], "{}", roots[index]);
    }
    for _ in 0..5 {
        let cache = cache(LanguageVersion::V2_0);
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let (cache, roots, clean, libraries) = (&cache, &roots, &clean, &libraries);
                scope.spawn(move || {
                    for step in 0..roots.len() {
                        let index = (step * 7 + thread * 5) % roots.len();
                        let compilation = run_on(cache, libraries, &roots[index]);
                        assert_eq!(outcome(&compilation), clean[index], "{}", roots[index]);
                    }
                });
            }
        });
    }
}

#[test]
fn an_invalid_model_library_does_not_change_a_valid_one() {
    let invalid = MODEL.replace("amount Decimal,", "amount Decimals,");
    let clean = outcome(&run(&LIBRARIES, CONSUMER));
    assert!(clean.1.is_some());
    // A root does not become an included Library, whatever its text.
    let shared = cache(LanguageVersion::V2_0);
    assert!(run_on(&shared, &LIBRARIES, &invalid).elm.is_none());
    assert_eq!(outcome(&run_on(&shared, &LIBRARIES, CONSUMER)), clean);
    assert!(run_on(&shared, &LIBRARIES, &invalid).elm.is_none());
    assert_eq!(outcome(&run_on(&shared, &LIBRARIES, CONSUMER)), clean);

    // Nor does an invalid version change a valid one.
    let invalid = invalid.replace("version '1.2.0'", "version '1.1.0'");
    let libraries = [LIBRARIES[0], ("ClinicalModel", "1.1.0", &invalid)];
    let shared = cache(LanguageVersion::V2_0);
    let old = CONSUMER.replace("version '1.2.0'", "version '1.1.0'");
    for _ in 0..2 {
        let compilation = run_on(&shared, &libraries, &old);
        // Reported at its source only, however the consumer uses the type.
        assert_eq!(
            found(&[("ClinicalModel-1.1.0.cql", &invalid)], &compilation),
            [(Code::UnresolvedName, "Decimals")]
        );
        assert_eq!(outcome(&run_on(&shared, &libraries, CONSUMER)), clean);
    }
}

#[test]
fn a_retrieve_of_an_included_type_is_not_silently_accepted() {
    for retrieve in ["[CM.Dose]", "[Dose]"] {
        let text = format!("library Root include ClinicalModel called CM define X: {retrieve}");
        let at = retrieve.trim_matches(['[', ']']);
        rejects(&LIBRARIES, &text, &[(Code::NotRetrievable, at)]);
    }
    rejects(
        &LIBRARIES,
        "library Root include ClinicalModel called CM context CM.Patient",
        &[(Code::UnresolvedName, "Patient")],
    );
}

#[test]
fn the_dependency_scan_lists_what_the_host_supplies() {
    let consumer = scan_dependencies(CONSUMER);
    assert_eq!(consumer.usings, []);
    let library = LibraryDependency {
        namespace: None,
        name: "ClinicalModel".to_owned(),
        version: Some("1.2.0".to_owned()),
    };
    assert_eq!(consumer.includes, [library]);
    // The external model is the model Library's own dependency.
    let model = scan_dependencies(MODEL);
    let using = ModelDependency {
        namespace: None,
        name: "FHIR".to_owned(),
        version: Some("4.0.1".to_owned()),
    };
    assert_eq!(model.usings, [using]);
    assert_eq!(model.includes, []);
}

#[test]
fn one_point_five_reports_the_model_library_only() {
    let one = |libraries: &[(&str, &str, &str)], text: &str| {
        run_on(&cache(LanguageVersion::V1_5), libraries, text)
    };
    let model = "library Shared define type Dose { a String } define Y: 1";
    let libraries = [("Shared", "", model)];
    for body in [
        "define X: Shared.Y",
        "parameter P Shared.Dose define X: P.a",
        "parameter P Dose define X: P.a",
    ] {
        let text = format!("library Root include Shared {body}");
        let compilation = one(&libraries, &text);
        assert!(compilation.elm.is_none());
        assert_eq!(
            found(&[("Shared-.cql", model)], &compilation),
            [(Code::LanguageVersionRequired, "type")],
            "{body}"
        );
    }
    // A Library's local name is no model in 1.5.
    let text = "library Root include Plain parameter P Plain.Dose";
    let compilation = one(&[("Plain", "", "library Plain define Dose: 1")], text);
    assert_eq!(
        found(&[("Root.cql", text)], &compilation),
        [(Code::UnresolvedName, "Plain")]
    );
    assert_eq!(
        compilation.diagnostics[0].message,
        "no model named `Plain` is declared"
    );
}
