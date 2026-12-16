//! Qualified and aliased model references under CQL 2.0 through the public compile seam (#133).
//!
//! - A `using` may qualify the model name by a namespace name and give it a local name with
//!   `called`; without one, the unqualified model name is the local name. Local names are
//!   unqualified and unique in a Library (spec: 03-developersguide#data-models-1).
//! - Type references, Contexts and Retrieves qualify by the local name; an unqualified class name
//!   is looked up in every model used (03-developersguide#multiple-data-models).
//! - The ELM `UsingDef` keeps the local name as `localIdentifier` and the fully qualified model
//!   name as `name` (04-logicalspecification#usingdef). Type names stay qualified by the Model
//!   Info's URL, whatever the local name.
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification. Elmforge emits `name` only when the `using` is qualified or aliased, so the ELM
//! of a 1.5.3 Library is unchanged.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Severity, Source, compile, to_json,
};
use serde_json::{Value, json};

const US_CORE: &str = "http://hl7.org/fhir/us/core";

/// Serves `USCore` in the namespace `hl7.fhir.us.core` at versions 7.0.0 and 8.0.0 (or with
/// no namespace), and `QDM`. Both declare a retrievable `Condition` and a `Patient` context.
struct Models;

impl Resolver for Models {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        let namespace = request.namespace;
        let version = request.version;
        match (request.name, namespace) {
            ("USCore", None | Some("hl7.fhir.us.core")) => match version {
                None | Some("7.0.0") => Some(Source::new("USCore-7.xml", model("USCore", "7.0.0"))),
                Some("8.0.0") => Some(Source::new("USCore-8.xml", model("USCore", "8.0.0"))),
                Some(_) => None,
            },
            ("QDM", None) => Some(Source::new("QDM.xml", model("QDM", "5.6"))),
            _ => None,
        }
    }

    fn library(&self, _request: &LibraryRequest<'_>) -> Option<Source> {
        None
    }
}

fn url(name: &str) -> String {
    if name == "USCore" {
        US_CORE.to_owned()
    } else {
        format!("urn:{name}")
    }
}

fn model(name: &str, version: &str) -> String {
    let url = url(name);
    format!(
        "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"{name}\" \
         version=\"{version}\" url=\"{url}\" patientClassName=\"{name}.Patient\">\
         <typeInfo xsi:type=\"ClassInfo\" name=\"Patient\" baseType=\"System.Any\" \
         identifier=\"{url}/Patient\" retrievable=\"true\">\
         <element name=\"id\" elementType=\"System.String\"/></typeInfo>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"Condition\" baseType=\"System.Any\" \
         identifier=\"{url}/Condition\" retrievable=\"true\" primaryCodePath=\"code\">\
         <element name=\"code\" elementType=\"System.Code\"/>\
         <element name=\"note\" elementType=\"System.String\"/></typeInfo>\
         <contextInfo name=\"Patient\" keyElement=\"id\">\
         <contextType namespace=\"{name}\" name=\"Patient\"/></contextInfo>\
         </modelInfo>"
    )
}

fn run(version: LanguageVersion, body: &str) -> (String, Compilation) {
    let text = format!("library Test\n{body}");
    let mut options = Options::default();
    options.language_version = version;
    let compilation = compile(
        &Source::new("Test.cql", text.as_str()),
        &Models,
        &Cache::new(options),
    );
    (text, compilation)
}

/// The ELM JSON of `body`, which must compile without errors under `version`.
#[track_caller]
fn elm(version: LanguageVersion, body: &str) -> Value {
    let (_, compilation) = run(version, body);
    assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
    let elm = compilation
        .elm
        .as_ref()
        .expect("ELM for a Library without errors");
    serde_json::from_str(&to_json(elm)).expect("ELM JSON")
}

/// The `UsingDef`s other than System, by their identifying fields.
fn usings(elm: &Value) -> Vec<Value> {
    let defs = elm["library"]["usings"]["def"].as_array().expect("usings");
    assert_eq!(defs[0]["localIdentifier"], "System", "{elm}");
    defs[1..]
        .iter()
        .map(|def| {
            let mut identity = json!({
                "localIdentifier": def["localIdentifier"],
                "uri": def["uri"],
            });
            for field in ["name", "version"] {
                if let Some(value) = def.get(field) {
                    identity[field] = value.clone();
                }
            }
            identity
        })
        .collect()
}

/// The definition called `name`.
fn statement<'a>(elm: &'a Value, name: &str) -> &'a Value {
    elm["library"]["statements"]["def"]
        .as_array()
        .and_then(|defs| defs.iter().find(|def| def["name"] == name))
        .expect("a statement of that name")
}

/// Each Diagnostic's code, severity, and the text it points at.
fn found(text: &str, compilation: &Compilation) -> Vec<(Code, Severity, String)> {
    compilation
        .diagnostics
        .iter()
        .map(|d| (d.code, d.severity, text[d.span.range()].to_owned()))
        .collect()
}

/// Compiles `body` under 2.0 and checks that it gets exactly one Diagnostic, an error with `code`
/// on `at`, and no ELM.
#[track_caller]
fn rejects(body: &str, code: Code, at: &str) {
    let (text, compilation) = run(LanguageVersion::V2_0, body);
    assert!(compilation.elm.is_none(), "{:?}", compilation.diagnostics);
    assert_eq!(
        found(&text, &compilation),
        [(code, Severity::Error, at.to_owned())]
    );
}

#[test]
fn a_qualified_and_aliased_model_resolves_types_contexts_and_retrieves_by_its_alias() {
    let elm = elm(
        LanguageVersion::V2_0,
        "using hl7.fhir.us.core.USCore version '7.0.0' called USC\n\
         context USC.Patient\n\
         define Conditions: [USC.Condition]\n\
         define Unqualified: [Condition]\n\
         define Notes: Conditions C return C.note\n\
         define function Note(c USC.Condition): c.note\n\
         define Cast: First(Conditions) as USC.Condition\n\
         define Subject: Patient",
    );
    assert_eq!(
        usings(&elm),
        [json!({
            "localIdentifier": "USC",
            "name": "hl7.fhir.us.core.USCore",
            "uri": US_CORE,
            "version": "7.0.0",
        })]
    );
    let condition = format!("{{{US_CORE}}}Condition");
    for name in ["Conditions", "Unqualified"] {
        let retrieve = &statement(&elm, name)["expression"];
        assert_eq!(retrieve["type"], "Retrieve", "{retrieve}");
        assert_eq!(retrieve["dataType"], condition.as_str(), "{retrieve}");
        assert_eq!(retrieve["templateId"], format!("{US_CORE}/Condition"));
        assert_eq!(statement(&elm, name)["context"], "USC.Patient");
    }
    let operand = &statement(&elm, "Note")["operand"][0]["operandTypeSpecifier"];
    assert_eq!(operand["name"], condition.as_str(), "{operand}");
    let cast = &statement(&elm, "Cast")["expression"];
    assert_eq!(cast["type"], "As", "{cast}");
    assert_eq!(
        cast["asTypeSpecifier"]["name"],
        condition.as_str(),
        "{cast}"
    );
    let contexts = &elm["library"]["contexts"]["def"];
    assert_eq!(contexts[0]["name"], "USC.Patient", "{contexts}");
    let patient = &statement(&elm, "Patient")["expression"];
    assert_eq!(patient["type"], "SingletonFrom", "{patient}");
    assert_eq!(
        patient["operand"]["dataType"],
        format!("{{{US_CORE}}}Patient")
    );
    assert_eq!(
        statement(&elm, "Subject")["resultTypeName"],
        format!("{{{US_CORE}}}Patient")
    );
}

#[test]
fn a_using_def_names_the_qualified_model_only_when_it_is_qualified_or_aliased() {
    let cases = [
        (
            "using USCore called USC",
            json!({ "localIdentifier": "USC", "name": "USCore", "uri": US_CORE }),
        ),
        (
            "using hl7.fhir.us.core.USCore",
            json!({ "localIdentifier": "USCore", "name": "hl7.fhir.us.core.USCore", "uri": US_CORE }),
        ),
        (
            "using USCore version '7.0.0'",
            json!({ "localIdentifier": "USCore", "uri": US_CORE, "version": "7.0.0" }),
        ),
    ];
    for (using, expected) in cases {
        let elm = elm(LanguageVersion::V2_0, &format!("{using}\ndefine A: 1"));
        assert_eq!(usings(&elm), [expected], "{using}");
    }
}

#[test]
fn a_qualified_model_is_referred_to_by_its_unqualified_name() {
    let elm = elm(
        LanguageVersion::V2_0,
        "using hl7.fhir.us.core.USCore\ncontext USCore.Patient\ndefine C: [USCore.Condition]",
    );
    let retrieve = &statement(&elm, "C")["expression"];
    assert_eq!(retrieve["dataType"], format!("{{{US_CORE}}}Condition"));
    rejects(
        "using hl7.fhir.us.core.USCore\ndefine C: [hl7.fhir.us.core.USCore.Condition]",
        Code::UnresolvedName,
        "hl7",
    );
}

#[test]
fn an_aliased_model_is_not_known_by_its_actual_name() {
    rejects(
        "using USCore called USC\ndefine C: [USCore.Condition]",
        Code::UnresolvedName,
        "USCore",
    );
    rejects(
        "using USCore called USC\ndefine function F(c USCore.Condition): c",
        Code::UnresolvedName,
        "USCore",
    );
    rejects(
        "using USCore called USC\ncontext USCore.Patient\ndefine A: 1",
        Code::UnresolvedName,
        "USCore",
    );
}

#[test]
fn a_local_name_is_unique_in_the_library() {
    rejects(
        "using USCore called M\nusing QDM called M\ndefine A: 1",
        Code::DuplicateName,
        "M",
    );
    rejects(
        "using USCore called QDM\nusing QDM\ndefine A: 1",
        Code::DuplicateName,
        "QDM",
    );
    rejects(
        "using USCore called System\ndefine A: 1",
        Code::DuplicateName,
        "System",
    );
    rejects(
        "using USCore called U\ndefine U: 1",
        Code::DuplicateName,
        "U",
    );
    // A model of the same name in another namespace is a different model.
    rejects(
        "using USCore\nusing hl7.fhir.us.core.USCore\ndefine A: 1",
        Code::DuplicateName,
        "USCore",
    );
}

#[test]
fn a_collision_points_at_the_first_declaration() {
    let (text, compilation) = run(
        LanguageVersion::V2_0,
        "using USCore called M\nusing QDM called M\ndefine A: [M.Condition]",
    );
    assert_eq!(
        compilation.diagnostics.len(),
        1,
        "{:?}",
        compilation.diagnostics
    );
    let diagnostic = &compilation.diagnostics[0];
    assert_eq!(diagnostic.code, Code::DuplicateName);
    let labels: Vec<&str> = diagnostic
        .labels
        .iter()
        .map(|label| &text[label.span.range()])
        .collect();
    assert_eq!(labels, ["M"]);
    assert!(diagnostic.labels[0].span.range().start < diagnostic.span.range().start);
}

#[test]
fn unqualified_class_names_are_ambiguous_across_models_whatever_their_local_names() {
    rejects(
        "using USCore called U\nusing QDM called Q\ndefine C: [Condition]",
        Code::AmbiguousTypeName,
        "Condition",
    );
    rejects(
        "using USCore called U\nusing QDM called Q\ncontext Patient\ndefine A: 1",
        Code::AmbiguousTypeName,
        "Patient",
    );
    let elm = elm(
        LanguageVersion::V2_0,
        "using USCore called U\nusing QDM called Q\ncontext Q.Patient\n\
         define C: [U.Condition]\ndefine D: [Q.Condition]",
    );
    assert_eq!(
        statement(&elm, "C")["expression"]["dataType"],
        format!("{{{US_CORE}}}Condition")
    );
    assert_eq!(
        statement(&elm, "D")["expression"]["dataType"],
        "{urn:QDM}Condition"
    );
    let identifiers: Vec<Value> = usings(&elm)
        .into_iter()
        .map(|using| using["localIdentifier"].clone())
        .collect();
    assert_eq!(identifiers, [json!("U"), json!("Q")]);
}

#[test]
fn one_model_may_have_two_local_names() {
    let elm = elm(
        LanguageVersion::V2_0,
        "using USCore called A\nusing USCore called B\ndefine C: [Condition]\n\
         define D: [B.Condition]",
    );
    assert_eq!(
        usings(&elm),
        [
            json!({ "localIdentifier": "A", "name": "USCore", "uri": US_CORE }),
            json!({ "localIdentifier": "B", "name": "USCore", "uri": US_CORE }),
        ]
    );
}

#[test]
fn a_repeated_using_declares_its_model_once() {
    for version in [LanguageVersion::V1_5, LanguageVersion::V2_0] {
        let elm = elm(
            version,
            "using USCore version '7.0.0'\nusing USCore\ndefine C: [USCore.Condition]",
        );
        assert_eq!(
            usings(&elm),
            [json!({ "localIdentifier": "USCore", "uri": US_CORE, "version": "7.0.0" })],
            "{version:?}"
        );
    }
    rejects(
        "using USCore called U\nusing USCore called U",
        Code::DuplicateName,
        "U",
    );
}

#[test]
fn a_system_alias_preserves_the_builtin_model_and_its_type_uri() {
    let elm = elm(
        LanguageVersion::V2_0,
        "using System called Sys\nparameter X Sys.Integer",
    );
    assert_eq!(
        usings(&elm),
        [json!({
            "localIdentifier": "Sys", "name": "System", "uri": "urn:hl7-org:elm-types:r1"
        })]
    );
    assert_eq!(
        elm["library"]["parameters"]["def"][0]["parameterTypeSpecifier"]["name"],
        "{urn:hl7-org:elm-types:r1}Integer"
    );
}

#[test]
fn two_versions_of_one_model_conflict_under_different_local_names() {
    rejects(
        "using USCore version '7.0.0' called A\nusing USCore version '8.0.0' called B\n\
         define C: [A.Condition]",
        Code::ModelVersionConflict,
        "using USCore version '8.0.0' called B",
    );
}

#[test]
fn a_missing_aliased_model_is_reported_once() {
    rejects(
        "using Nope called N\ncontext N.Patient\ndefine C: [N.Condition]\n\
         define function F(c N.Condition): c",
        Code::ModelNotFound,
        "using Nope called N",
    );
    rejects(
        "using hl7.fhir.us.core.USCore version '9.0.0' called U\ndefine C: [U.Condition]",
        Code::ModelNotFound,
        "using hl7.fhir.us.core.USCore version '9.0.0' called U",
    );
}

#[test]
fn cql_1_5_reports_only_the_version_for_an_alias_or_a_namespace() {
    for (body, at) in [
        (
            "using USCore called USC\ncontext USC.Patient\ndefine C: [USC.Condition]",
            "called USC",
        ),
        (
            "using hl7.fhir.us.core.USCore\ncontext USCore.Patient\ndefine C: [USCore.Condition]",
            "hl7.fhir.us.core.USCore",
        ),
    ] {
        let (text, compilation) = run(LanguageVersion::V1_5, body);
        assert!(compilation.elm.is_none());
        assert_eq!(
            found(&text, &compilation),
            [(
                Code::LanguageVersionRequired,
                Severity::Error,
                at.to_owned()
            )],
            "{body}"
        );
    }
}
