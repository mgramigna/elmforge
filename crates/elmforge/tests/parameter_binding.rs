//! An include's `bind` clause under CQL 2.0, through the public compile seam (#134).
//!
//! - `include … bind { <parameter>: <value>, … }` gives values for the included Library's
//!   parameters. A value is evaluated like any parameter value: it may refer to the including
//!   Library's parameters and may not retrieve (spec: 03-developersguide#parameter-binding).
//! - The ELM `IncludeDef` carries the values as its `bind` Tuple
//!   (04-logicalspecification, `IncludeDef` in the 2.0 `library.xsd`).
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification. The publication does not say how a bound value is typed. Elmforge treats each
//! element as an assignment to the parameter it names: the name must be a public parameter of the
//! included Library, bound once, and the value must convert implicitly to the parameter's type,
//! as a parameter's default must. The emitted Tuple holds the converted values.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Severity, Source, compile, scan_dependencies, to_json,
};
use serde_json::{Value, json};

const DATE_TIME: &str = "{urn:hl7-org:elm-types:r1}DateTime";
const DECIMAL: &str = "{urn:hl7-org:elm-types:r1}Decimal";
const INTEGER: &str = "{urn:hl7-org:elm-types:r1}Integer";

/// A Library with parameters to bind: two public, one private, and an expression.
const SHARED: &str = "library Shared\n\
                      parameter AsOf DateTime\n\
                      parameter Rate Decimal default 1.0\n\
                      private parameter Hidden Integer\n\
                      define Now: AsOf\n\
                      define function Twice(n Integer): n * 2";

const OTHER: &str = "library Other\nparameter Rate Decimal\ndefine One: 1";

/// Includes `Shared` and binds its own parameter.
const MIDDLE: &str = "library Middle\n\
                      include Shared bind { Rate: Factor }\n\
                      parameter Factor Decimal\n\
                      define Rate: Shared.Rate";

/// Included Libraries, by name.
struct Libraries(&'static [(&'static str, &'static str)]);

const LIBRARIES: Libraries = Libraries(&[
    ("Shared", SHARED),
    ("Other", OTHER),
    ("Middle", MIDDLE),
    (
        "Broken",
        "library Broken\ninclude Shared bind { Missing: 1 }\ndefine One: 1",
    ),
]);

impl Resolver for Libraries {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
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

fn run(version: LanguageVersion, body: &str) -> (String, Compilation) {
    let text = format!("library Root\n{body}");
    let cache = Cache::new(options(version));
    let compilation = compile(&Source::new("Root.cql", text.as_str()), &LIBRARIES, &cache);
    (text, compilation)
}

/// The ELM JSON of a compilation without errors.
#[track_caller]
fn json_of(compilation: &Compilation) -> Value {
    assert!(!compilation.has_errors(), "{:?}", compilation.diagnostics);
    let elm = compilation
        .elm
        .as_ref()
        .expect("ELM for a Library without errors");
    serde_json::from_str(&to_json(elm)).expect("ELM JSON")
}

/// The `IncludeDef`s of `body`, which must compile without errors under 2.0.
#[track_caller]
fn includes(body: &str) -> Vec<Value> {
    let (_, compilation) = run(LanguageVersion::V2_0, body);
    include_defs(&json_of(&compilation))
}

fn include_defs(elm: &Value) -> Vec<Value> {
    elm["library"]["includes"]["def"]
        .as_array()
        .expect("includes")
        .clone()
}

/// The names a `bind` Tuple binds, in order, each with its value.
fn bound(include: &Value) -> Vec<(&str, &Value)> {
    include["bind"]["element"]
        .as_array()
        .expect("a bind Tuple")
        .iter()
        .map(|element| (element["name"].as_str().expect("a name"), &element["value"]))
        .collect()
}

/// Each Diagnostic's source, code, severity, and the text it points at.
fn found(text: &str, compilation: &Compilation) -> Vec<(String, Code, Severity, String)> {
    compilation
        .diagnostics
        .iter()
        .map(|d| {
            let source = d.span.source.as_str();
            let text = if source == "Root.cql" { text } else { "" };
            let at = text.get(d.span.range()).unwrap_or_default();
            (source.to_owned(), d.code, d.severity, at.to_owned())
        })
        .collect()
}

/// Compiles `body` under 2.0 and checks that it gets exactly one Diagnostic, an error with `code`
/// on `at` in the root, and no ELM.
#[track_caller]
fn rejects(body: &str, code: Code, at: &str) {
    let (text, compilation) = run(LanguageVersion::V2_0, body);
    assert!(compilation.elm.is_none(), "{:?}", compilation.diagnostics);
    assert_eq!(
        found(&text, &compilation),
        [("Root.cql".to_owned(), code, Severity::Error, at.to_owned())]
    );
}

#[test]
fn a_bind_clause_is_the_tuple_of_its_include_def() {
    let defs = includes(
        "include Other\n\
         include Shared called S\n  bind { AsOf: end of \"Measurement Period\", Rate: 0.5 }\n\
         parameter \"Measurement Period\" Interval<DateTime>\n\
         define Now: S.Now",
    );
    assert_eq!(defs.len(), 2);
    assert_eq!(defs[0]["path"], "Other");
    assert!(defs[0].get("bind").is_none(), "{}", defs[0]);

    let include = &defs[1];
    assert_eq!(include["localIdentifier"], "S");
    assert_eq!(include["path"], "Shared");
    // The declaration reaches the end of its bind clause.
    assert_eq!(include["locator"], "3:1-4:55");
    let bind = &include["bind"];
    assert_eq!(bind["locator"], "4:8-4:55");
    assert_eq!(
        bind["resultTypeSpecifier"]["type"], "TupleTypeSpecifier",
        "{bind}"
    );

    let [(first, as_of), (second, rate)] = bound(include)[..] else {
        unreachable!("{bind}")
    };
    assert_eq!((first, second), ("AsOf", "Rate"));
    assert_eq!(as_of["type"], "End");
    assert_eq!(as_of["resultTypeName"], DATE_TIME);
    assert_eq!(as_of["operand"]["type"], "ParameterRef");
    assert_eq!(as_of["operand"]["name"], "Measurement Period");
    assert!(as_of["operand"].get("libraryName").is_none(), "{as_of}");
    assert_eq!(rate["type"], "Literal");
    assert_eq!(rate["valueType"], DECIMAL);
    assert_eq!(rate["value"], "0.5");
}

#[test]
fn the_tuple_type_is_the_types_of_the_bound_parameters() {
    let defs = includes("include Shared bind Tuple { Rate: Scale }\nparameter Scale Integer");
    let bind = &defs[0]["bind"];
    let elements: Vec<Value> = bind["resultTypeSpecifier"]["element"]
        .as_array()
        .expect("tuple elements")
        .iter()
        .map(|element| json!([element["name"], element["elementType"]["name"]]))
        .collect();
    assert_eq!(elements, [json!(["Rate", DECIMAL])]);
}

#[test]
fn a_value_converts_implicitly_to_the_parameter_type() {
    let defs = includes(
        "include Shared bind { Rate: Scale, AsOf: null }\n\
         parameter Scale Integer",
    );
    let [("Rate", rate), ("AsOf", as_of)] = bound(&defs[0])[..] else {
        unreachable!("{}", defs[0])
    };
    assert_eq!(rate["type"], "ToDecimal");
    assert_eq!(rate["resultTypeName"], DECIMAL);
    assert_eq!(rate["operand"]["type"], "ParameterRef");
    assert_eq!(rate["operand"]["name"], "Scale");
    assert_eq!(rate["operand"]["resultTypeName"], INTEGER);
    assert_eq!(as_of["type"], "As");
    assert_eq!(as_of["resultTypeName"], DATE_TIME);
    assert_eq!(as_of["operand"]["type"], "Null");
}

#[test]
fn a_value_may_compute_with_system_operators_and_parameters() {
    let defs = includes(
        "include Shared bind { Rate: Base * 2 + Coalesce(Extra, 0.0) }\n\
         parameter Base Decimal\n\
         parameter Extra Decimal default 0.25",
    );
    let [("Rate", rate)] = bound(&defs[0])[..] else {
        unreachable!("{}", defs[0])
    };
    assert_eq!(rate["type"], "Add");
    assert_eq!(rate["operand"][0]["type"], "Multiply");
    assert_eq!(rate["operand"][0]["operand"][0]["name"], "Base");
    assert_eq!(rate["operand"][1]["type"], "Coalesce");
}

#[test]
fn an_empty_bind_clause_binds_nothing() {
    let defs = includes("include Shared bind { : }");
    assert_eq!(defs[0]["bind"]["element"], json!([]));
    rejects("include Shared bind {}", Code::UnexpectedToken, "}");
    rejects(
        "include Shared bind 1\ndefine One: 1",
        Code::UnexpectedToken,
        "1",
    );
}

#[test]
fn bindings_are_local_to_each_include() {
    // One Library, included twice with different values, and a second Library with a parameter
    // of the same name.
    let defs = includes(
        "include Shared called A bind { Rate: 1.0 }\n\
         include Shared called B bind { Rate: 2.0, AsOf: @2026T }\n\
         include Other bind { Rate: 3.0 }\n\
         include Shared called C",
    );
    let rates: Vec<Option<Vec<(&str, &str)>>> = defs
        .iter()
        .map(|include| {
            include.get("bind").map(|_| {
                bound(include)
                    .into_iter()
                    .map(|(name, value)| (name, value["value"].as_str().unwrap_or("")))
                    .collect()
            })
        })
        .collect();
    assert_eq!(
        rates,
        [
            Some(vec![("Rate", "1.0")]),
            Some(vec![("Rate", "2.0"), ("AsOf", "")]),
            Some(vec![("Rate", "3.0")]),
            None,
        ]
    );
}

#[test]
fn two_roots_bind_one_shared_dependency_differently() {
    let cache = Cache::new(options(LanguageVersion::V2_0));
    let root = |name: &str, bind: &str| {
        let text = format!("library {name}\ninclude Shared{bind}\ndefine Now: Shared.Now");
        let source = Source::new(format!("{name}.cql"), text);
        json_of(&compile(&source, &LIBRARIES, &cache))
    };
    let first = root("First", " bind { Rate: 1.0 }");
    let unbound = root("Unbound", "");
    let second = root("Second", " bind { Rate: 2.0, AsOf: @2026T }");
    // The cached dependency is the same for all three; compiling again in another order, each
    // with a cache of its own, gives the same ELM.
    for (name, bind, expected) in [
        ("Second", " bind { Rate: 2.0, AsOf: @2026T }", &second),
        ("Unbound", "", &unbound),
        ("First", " bind { Rate: 1.0 }", &first),
    ] {
        let fresh = Cache::new(options(LanguageVersion::V2_0));
        let text = format!("library {name}\ninclude Shared{bind}\ndefine Now: Shared.Now");
        let source = Source::new(format!("{name}.cql"), text);
        assert_eq!(&json_of(&compile(&source, &LIBRARIES, &fresh)), expected);
    }

    let (first, second) = (include_defs(&first), include_defs(&second));
    let [("Rate", rate)] = bound(&first[0])[..] else {
        unreachable!("{}", first[0])
    };
    assert_eq!(rate["value"], "1.0");
    let [("Rate", rate), ("AsOf", as_of)] = bound(&second[0])[..] else {
        unreachable!("{}", second[0])
    };
    assert_eq!(rate["value"], "2.0");
    assert_eq!(as_of["type"], "DateTime");
    assert!(include_defs(&unbound)[0].get("bind").is_none());
}

#[test]
fn an_included_library_binds_its_own_includes() {
    // `Middle` binds `Shared.Rate`; the root's include of `Shared` is not bound by it.
    let defs = includes("include Middle\ninclude Shared\ndefine Rate: Middle.Rate");
    assert!(defs.iter().all(|include| include.get("bind").is_none()));

    let (_, compilation) = run(LanguageVersion::V2_0, "include Broken");
    assert!(compilation.elm.is_none());
    let found: Vec<_> = compilation
        .diagnostics
        .iter()
        .map(|d| (d.span.source.as_str(), d.code))
        .collect();
    assert_eq!(found, [("Broken.cql", Code::UnresolvedName)]);
}

#[test]
fn a_target_must_be_a_public_parameter_of_the_included_library() {
    rejects(
        "include Shared bind { Missing: 1 }",
        Code::UnresolvedName,
        "Missing",
    );
    // An expression is not a parameter, and neither is a function.
    rejects(
        "include Shared bind { Now: @2026T }",
        Code::UnresolvedName,
        "Now",
    );
    rejects(
        "include Shared bind { Twice: 1 }",
        Code::UnresolvedName,
        "Twice",
    );
    rejects(
        "include Shared bind { Hidden: 1 }",
        Code::PrivateAccess,
        "Hidden",
    );
    // The including Library's own parameter is not a target.
    rejects(
        "include Shared bind { Scale: 1 }\nparameter Scale Integer",
        Code::UnresolvedName,
        "Scale",
    );
    // A parameter of another included Library is not one either.
    rejects(
        "include Other called O bind { AsOf: @2026T }\ninclude Shared",
        Code::UnresolvedName,
        "AsOf",
    );
}

#[test]
fn a_target_is_bound_once() {
    let (text, compilation) = run(
        LanguageVersion::V2_0,
        "include Shared bind { Rate: 1.0, AsOf: @2026T, Rate: 2.0 }",
    );
    assert!(compilation.elm.is_none());
    assert_eq!(
        found(&text, &compilation),
        [(
            "Root.cql".to_owned(),
            Code::DuplicateName,
            Severity::Error,
            "Rate".to_owned()
        )]
    );
    let diagnostic = &compilation.diagnostics[0];
    let second = text.rfind("Rate").expect("the second Rate");
    assert_eq!(diagnostic.span.range().start, second);
    let first = text.find("Rate").expect("the first Rate");
    assert_eq!(diagnostic.labels[0].span.range().start, first);
}

#[test]
fn a_value_must_convert_to_the_parameter_type() {
    rejects(
        "include Shared bind { Rate: 'high' }",
        Code::TypeMismatch,
        "'high'",
    );
    // Decimal does not narrow to Integer implicitly, and a list is not its element.
    rejects(
        "include Shared bind { AsOf: Scale }\nparameter Scale Integer",
        Code::TypeMismatch,
        "Scale",
    );
    rejects(
        "include Shared bind { Rate: { 1.0 } }",
        Code::TypeMismatch,
        "{ 1.0 }",
    );
}

#[test]
fn a_value_reaches_only_the_including_librarys_parameters() {
    let scope = Code::BindOutOfScope;
    rejects(
        "include Shared bind { Rate: Fixed }\ndefine Fixed: 1.0",
        scope,
        "Fixed",
    );
    rejects(
        "include Shared bind { Rate: Half(1.0) }\n\
         define function Half(n Decimal): n / 2",
        scope,
        "Half",
    );
    // Neither the Library being bound nor another include is in scope, even for a parameter.
    rejects(
        "include Shared bind { AsOf: Shared.AsOf }",
        scope,
        "Shared.AsOf",
    );
    rejects(
        "include Other\ninclude Shared bind { Rate: Other.Rate }",
        scope,
        "Other.Rate",
    );
    rejects(
        "include Shared bind { Rate: Shared.Twice(1) }",
        scope,
        "Shared.Twice(1)",
    );
    // Terminology declarations are not parameters.
    rejects(
        "include Shared bind { Rate: Exists(VS) }\nvalueset VS: 'urn:vs'",
        scope,
        "VS",
    );
    rejects(
        "include Shared bind { Rate: Unknown }",
        Code::UnresolvedName,
        "Unknown",
    );
    assert_eq!(scope.as_str(), "parameter/bind-out-of-scope");
}

#[test]
fn a_value_may_not_retrieve() {
    rejects(
        "include Shared bind { Rate: Count([Condition]) }",
        Code::BindOutOfScope,
        "[Condition]",
    );
    rejects(
        "include Shared bind { Rate: Count([Condition: Scale]) }\nparameter Scale Integer",
        Code::BindOutOfScope,
        "[Condition: Scale]",
    );
}

#[test]
fn a_parameter_default_still_may_not_refer_to_a_parameter() {
    rejects(
        "include Shared bind { Rate: Scale }\n\
         parameter Scale Decimal\n\
         parameter Double Decimal default Scale",
        Code::NonConstantDefault,
        "Scale",
    );
}

#[test]
fn a_failed_include_reports_only_itself() {
    let (text, compilation) = run(
        LanguageVersion::V2_0,
        "include Nowhere bind { Rate: 1.0, Anything: Scale }\nparameter Scale Integer",
    );
    assert_eq!(
        found(&text, &compilation),
        [(
            "Root.cql".to_owned(),
            Code::LibraryNotFound,
            Severity::Error,
            "include Nowhere bind { Rate: 1.0, Anything: Scale }".to_owned()
        )]
    );
    // Its values are still checked.
    let (text, compilation) = run(
        LanguageVersion::V2_0,
        "include Nowhere bind { Rate: Fixed }\ndefine Fixed: 1.0",
    );
    let codes: Vec<Code> = found(&text, &compilation)
        .into_iter()
        .map(|d| d.1)
        .collect();
    assert_eq!(codes, [Code::LibraryNotFound, Code::BindOutOfScope]);
}

#[test]
fn an_unbound_include_is_the_same_under_both_versions() {
    let body = "include Shared called S\ninclude Other\ndefine Now: S.Now";
    let (_, before) = run(LanguageVersion::V1_5, body);
    let (_, after) = run(LanguageVersion::V2_0, body);
    let before = json_of(&before);
    assert_eq!(before, json_of(&after));
    for include in include_defs(&before) {
        assert!(include.get("bind").is_none(), "{include}");
    }
}

#[test]
fn a_bind_clause_needs_cql_2_0() {
    let body = "include Shared bind { Rate: Missing, Unknown: [Condition] }\n\
                include Other\n\
                define One: Other.One";
    let (text, compilation) = run(LanguageVersion::V1_5, body);
    assert!(compilation.elm.is_none());
    // One Diagnostic, at the clause; nothing in it is checked.
    assert_eq!(
        found(&text, &compilation),
        [(
            "Root.cql".to_owned(),
            Code::LanguageVersionRequired,
            Severity::Error,
            "bind { Rate: Missing, Unknown: [Condition] }".to_owned()
        )]
    );
    assert!(compilation.diagnostics[0].message.contains("`bind` clause"));
}

#[test]
fn later_syntax_inside_a_bind_clause_is_still_one_diagnostic() {
    // Each value uses 2.0 syntax of its own; the include survives, so `Shared.Now` resolves.
    for value in [
        "if 1 ~in { 1 } then 1.0 else 0.0",
        "Count({ 1 } union all ordered { 2 })",
        "Count(Concept {}.codes)",
    ] {
        let clause = format!("bind {{ Rate: {value} }}");
        let body = format!("include Shared {clause}\ninclude Other\ndefine Now: Shared.Now");
        let (text, compilation) = run(LanguageVersion::V1_5, &body);
        assert_eq!(
            found(&text, &compilation),
            [(
                "Root.cql".to_owned(),
                Code::LanguageVersionRequired,
                Severity::Error,
                clause
            )],
            "{value}"
        );
        let scanned: Vec<String> = scan_dependencies(&text)
            .includes
            .into_iter()
            .map(|include| include.name)
            .collect();
        assert_eq!(scanned, ["Shared", "Other"], "{value}");
    }
    // The first of them compiles under 2.0.
    let defs = includes("include Shared bind { Rate: if 1 ~in { 1 } then 1.0 else 0.0 }");
    assert_eq!(bound(&defs[0])[0].1["type"], "If");
}

#[test]
fn a_malformed_bind_clause_before_2_0_keeps_its_include() {
    let body = "include Shared bind { Rate: }
include Other
define Now: Shared.Now";
    let (text, compilation) = run(LanguageVersion::V1_5, body);
    assert_eq!(
        found(&text, &compilation),
        [(
            "Root.cql".to_owned(),
            Code::LanguageVersionRequired,
            Severity::Error,
            "bind { Rate: }".to_owned()
        )]
    );
    let scanned = scan_dependencies(&text).includes;
    assert_eq!(scanned.len(), 2);
}

#[test]
fn bind_stays_an_identifier_before_2_0() {
    let body = "include Shared\n\
                parameter bind Integer default 1\n\
                define Twice: bind * 2";
    let (_, compilation) = run(LanguageVersion::V1_5, body);
    let elm = json_of(&compilation);
    assert_eq!(elm["library"]["parameters"]["def"][0]["name"], "bind");
    assert!(include_defs(&elm)[0].get("bind").is_none());
}

#[test]
fn bound_values_keep_their_meaning_without_metadata() {
    let mut options = options(LanguageVersion::V2_0);
    options.result_types = false;
    options.locators = false;
    options.local_ids = false;
    options.signatures = false;
    options.narrative = false;
    let text = "library Root\ninclude Shared bind { Rate: Scale, AsOf: @2026T }\n\
                parameter Scale Integer";
    let compilation = compile(
        &Source::new("Root.cql", text),
        &LIBRARIES,
        &Cache::new(options),
    );
    let include = &include_defs(&json_of(&compilation))[0];
    assert_eq!(
        include["bind"],
        json!({
            "annotation": [],
            "element": [
                {
                    "name": "Rate",
                    "value": {
                        "type": "ToDecimal",
                        "annotation": [],
                        "signature": [],
                        "operand": { "type": "ParameterRef", "annotation": [], "name": "Scale" },
                    },
                },
                {
                    "name": "AsOf",
                    "value": {
                        "type": "DateTime",
                        "annotation": [],
                        "signature": [],
                        "year": {
                            "type": "Literal",
                            "annotation": [],
                            "valueType": INTEGER,
                            "value": "2026",
                        },
                    },
                },
            ],
        })
    );
}

#[test]
fn narrative_covers_the_bind_clause() {
    let (_, compilation) = run(
        LanguageVersion::V2_0,
        "include Shared called S bind { Rate: Scale }\nparameter Scale Integer",
    );
    let include = &include_defs(&json_of(&compilation))[0];
    let narrative = include["annotation"][0]["s"].to_string();
    for chunk in ["include ", "bind ", "Rate: ", "Scale"] {
        assert!(narrative.contains(chunk), "{chunk}: {narrative}");
    }
}

#[test]
fn the_dependency_scan_reads_past_bind_clauses() {
    let dependencies = scan_dependencies(
        "library Root\n\
         include Shared version '1' called S bind { AsOf: end of \"Measurement Period\" }\n\
         include Common.Other bind Tuple { Rate: Scale * 2, Limit: { 1, 2 } }\n\
         include Last\n\
         parameter Scale Decimal",
    );
    let found: Vec<(Option<&str>, &str, Option<&str>)> = dependencies
        .includes
        .iter()
        .map(|include| {
            (
                include.namespace.as_deref(),
                include.name.as_str(),
                include.version.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        found,
        [
            (None, "Shared", Some("1")),
            (Some("Common"), "Other", None),
            (None, "Last", None),
        ]
    );
}
