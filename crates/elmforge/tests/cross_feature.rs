//! The Library and model features of CQL 2.0 in one compilation, through the public compile seam
//! (#123): declared types, a declared context, and declared conversions in a model Library,
//! Retrieves of its types, a bound parameter, and a default comparison precision.
//!
//! Each feature has tests of its own. These check what the features do to each other, across three
//! Libraries of which two include the third, and that a shared cache, the order of compiles, and
//! threads change none of it.
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification: 03-developersguide#defining-class-types, #defining-contexts,
//! #defining-conversions, #parameter-binding, and #defaultcomparisonprecision, and
//! 04-logicalspecification#retrieve.
#![cfg(test)]

use std::sync::Barrier;
use std::thread;

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Source, compile, to_json,
};
use serde_json::{Value, json};

const FHIR: &str = r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" name="FHIR" version="4.0.1"
    url="http://hl7.org/fhir">
  <typeInfo xsi:type="ClassInfo" name="Element" baseType="System.Any">
    <element name="id" elementType="System.String"/></typeInfo>
</modelInfo>"#;

/// The model: a type over FHIR's, a private type, a context, and a conversion of each kind.
const CLINIC: &str = "\
library ClinicModel version '1.0.0'
using FHIR version '4.0.1'
define type Participant { id String } identifier 'http://example.org/Participant' retrievable
define context Participant of type Participant with key { id }
define type Dose extends FHIR.Element { amount Decimal, route Route }
define private type Route { code Code }
define type Administration { subject Participant, medication Concept, dose Dose, given DateTime }
  identifier 'http://example.org/Administration'
  retrievable
  primary code path medication
  related to Participant by { subject }
define implicit conversion from Dose to Quantity using ToMilligrams
define explicit conversion from Dose to String using Describe
define private implicit conversion from Route to Code using RouteCode
define function ToMilligrams(dose Dose): Quantity { value: dose.amount, unit: 'mg' }
define function Describe(dose Dose): ToString(dose.amount) + ' mg'
define function RouteCode(route Route): route.code
";

/// Shared logic over the model, with parameters to bind.
const SHARED: &str = "\
library Shared version '2.0.0'
include ClinicModel version '1.0.0' called CM
parameter Cutoff DateTime
parameter MaxDose Quantity default 10 'mg'
context CM.Participant
define function Early(item CM.Administration): item.given before Cutoff
define function EarlyThatDay(item CM.Administration): item.given before day of Cutoff
define function Within(item CM.Administration): item.dose <= MaxDose
";

const POLICY: &str = "#DefaultComparisonPrecision: 'minute' default included libraries\n";

const ROOT: &str = "\
library Root version '3.0.0'
include ClinicModel version '1.0.0' called Clinic
include Shared version '2.0.0' called S bind { Cutoff: end of Period, MaxDose: 5 'mg' }
codesystem CS: 'http://example.org/cs'
valueset Opioids: 'http://example.org/opioids'
code Morphine: 'm' from CS
parameter Period Interval<DateTime>
context Unfiltered
define Index: First([Clinic.Participant])
define Related: [Index -> Clinic.Administration: Opioids]
context Clinic.Participant
define Given: [Administration: Opioids] A
  where A.given during Period and S.Early(A) and S.Within(A)
define Direct: [Clinic.Administration: Morphine]
define Large: Given A where A.dose > 5 'mg'
define Described: Given A return convert A.dose to String
define Late: Given A where A.given after end of Period
define LateThatDay: Given A where A.given after day of end of Period
define Subject: Participant.id
";

/// Libraries by name and version, as the Resolver finds them, which roots are too.
#[derive(Clone)]
struct Libraries(Vec<(&'static str, String)>);

impl Resolver for Libraries {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        (request.name == "FHIR").then(|| Source::new("FHIR.xml", FHIR))
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let version = match request.name {
            "ClinicModel" => "1.0.0",
            "Shared" => "2.0.0",
            _ => return None,
        };
        (request.version == Some(version)).then(|| self.source(request.name))
    }
}

impl Libraries {
    fn new() -> Self {
        Self(vec![
            ("ClinicModel", CLINIC.to_owned()),
            ("Shared", SHARED.to_owned()),
            ("Root", format!("{POLICY}{ROOT}")),
        ])
    }

    /// Replaces `from`, which `name` has once, with `to`.
    #[track_caller]
    fn edit(mut self, name: &str, from: &str, to: &str) -> Self {
        let (_, text) = self.0.iter_mut().find(|(n, _)| *n == name).expect("name");
        assert_eq!(text.matches(from).count(), 1, "{from}");
        *text = text.replacen(from, to, 1);
        self
    }

    fn append(mut self, name: &str, more: &str) -> Self {
        let (_, text) = self.0.iter_mut().find(|(n, _)| *n == name).expect("name");
        text.push_str(more);
        self
    }

    fn source(&self, name: &str) -> Source {
        let (_, text) = self.0.iter().find(|(n, _)| *n == name).expect("name");
        Source::new(format!("{name}.cql"), text.as_str())
    }

    fn compile(&self, root: &str, cache: &Cache) -> Compilation {
        compile(&self.source(root), self, cache)
    }

    /// Compiles `Root` on a cache of its own, which must fail with exactly `expected`, each as its
    /// code, its source, and the text it points at.
    #[track_caller]
    fn rejects(&self, expected: &[(Code, &str, &str)]) {
        let compilation = self.compile("Root", &cache());
        assert!(compilation.elm.is_none());
        assert_eq!(compilation.included, []);
        assert_eq!(compilation.unchanged, []);
        assert_eq!(
            self.found(&compilation),
            expected
                .iter()
                .map(|&(code, name, at)| (code, format!("{name}.cql"), at.to_owned()))
                .collect::<Vec<_>>(),
            "{:#?}",
            compilation.diagnostics
        );
    }

    fn found(&self, compilation: &Compilation) -> Vec<(Code, String, String)> {
        let diagnostics = compilation.diagnostics.iter().map(|d| {
            assert!(d.is_error(), "{d:?}");
            let source = d.span.source.as_str();
            let text = self.source(source.trim_end_matches(".cql")).text;
            let at = text[d.span.range()].to_owned();
            (d.code, source.to_owned(), at)
        });
        diagnostics.collect()
    }
}

fn cache() -> Cache {
    let mut options = Options::default();
    options.language_version = LanguageVersion::V2_0;
    Cache::new(options)
}

fn json(library: &elmforge::elm::Library) -> Value {
    serde_json::from_str(&to_json(library)).expect("ELM JSON")
}

/// The ELM of a compilation without Diagnostics.
#[track_caller]
fn root(compilation: &Compilation) -> Value {
    assert_eq!(compilation.diagnostics, []);
    json(compilation.elm.as_ref().expect("ELM"))
}

/// `value` without locators, `localId`s, annotations, result types, signatures, and empty lists.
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

/// The expression of the definition or function `name`.
#[track_caller]
fn expression(elm: &Value, name: &str) -> Value {
    let defs = elm["library"]["statements"]["def"].as_array();
    let def = defs.and_then(|defs| defs.iter().find(|def| def["name"] == name));
    semantic(&def.expect("a statement of that name")["expression"])
}

fn scoped(path: &str) -> Value {
    json!({ "type": "Property", "path": path, "scope": "A" })
}

fn parameter(name: &str) -> Value {
    json!({ "type": "ParameterRef", "name": name })
}

fn mg(value: u32) -> Value {
    json!({ "type": "Quantity", "value": value, "unit": "mg" })
}

fn call(library: &str, name: &str, operand: &Value) -> Value {
    json!({ "type": "FunctionRef", "libraryName": library, "name": name, "operand": [operand] })
}

/// A Retrieve of Administrations by their primary code path.
fn administrations(comparator: &str, codes: &Value) -> Value {
    json!({
        "type": "Retrieve",
        "dataType": "{ClinicModel}Administration",
        "templateId": "http://example.org/Administration",
        "codeProperty": "medication",
        "codeComparator": comparator,
        "codes": codes,
    })
}

fn opioids() -> Value {
    administrations(
        "in",
        &json!({ "type": "ValueSetRef", "name": "Opioids", "preserve": true }),
    )
}

#[test]
fn the_model_library_describes_its_types_context_and_conversions() {
    let elm = root(&Libraries::new().compile("ClinicModel", &cache()));
    let defs = semantic(&elm["library"]["infoDefs"]["def"]);
    let defs = defs.as_array().expect("infoDefs");
    let kinds: Vec<_> = defs
        .iter()
        .map(|def| (&def["type"], def.get("name").or(def.get("functionName"))))
        .collect();
    let class = json!("ClassInfoDef");
    let conversion = json!("ConversionInfoDef");
    assert_eq!(
        kinds,
        [
            (&class, Some(&json!("Participant"))),
            (&json!("ContextInfoDef"), Some(&json!("Participant"))),
            (&class, Some(&json!("Dose"))),
            (&class, Some(&json!("Route"))),
            (&class, Some(&json!("Administration"))),
            (&conversion, Some(&json!("ClinicModel.ToMilligrams"))),
            (&conversion, Some(&json!("ClinicModel.Describe"))),
            (&conversion, Some(&json!("ClinicModel.RouteCode"))),
        ]
    );
    let named = |name: &str| json!({ "type": "NamedTypeSpecifier", "name": name });
    assert_eq!(
        defs[1],
        json!({
            "type": "ContextInfoDef",
            "name": "Participant",
            "contextType": { "name": "{ClinicModel}Participant" },
            "keyElement": ["id"],
        })
    );
    assert_eq!(
        defs[2]["baseTypeSpecifier"],
        named("{http://hl7.org/fhir}Element")
    );
    assert_eq!(defs[4]["retrievable"], true);
    assert_eq!(defs[4]["primaryCodePath"], "medication");
    assert_eq!(
        defs[4]["contextRelationship"],
        json!([{ "context": "Participant", "relatedKeyElement": ["subject"] }])
    );
    assert_eq!(defs[5]["fromTypeSpecifier"], named("{ClinicModel}Dose"));
}

#[test]
fn the_root_combines_the_features_of_both_libraries() {
    let elm = root(&Libraries::new().compile("Root", &cache()));

    // Both Libraries are includes, and the model is not a `UsingDef`. What an include brings stays
    // in the ELM of its Library.
    let usings = elm["library"]["usings"]["def"].as_array().expect("usings");
    assert_eq!(usings.len(), 1, "System only");
    assert!(elm["library"].get("infoDefs").is_none());
    assert_eq!(
        semantic(&elm["library"]["includes"]["def"]),
        json!([
            { "localIdentifier": "Clinic", "path": "ClinicModel", "version": "1.0.0" },
            {
                "localIdentifier": "S",
                "path": "Shared",
                "version": "2.0.0",
                "bind": { "element": [
                    {
                        "name": "Cutoff",
                        "value": { "type": "End", "operand": parameter("Period") },
                    },
                    { "name": "MaxDose", "value": mg(5) },
                ] },
            },
        ])
    );
    assert_eq!(
        semantic(&elm["library"]["contexts"]["def"]),
        json!([{ "name": "Unfiltered" }, { "name": "Clinic.Participant" }])
    );

    // The implicit definition of the declared context, and a Retrieve related to it.
    let subject = json!({
        "type": "Retrieve",
        "dataType": "{ClinicModel}Participant",
        "templateId": "http://example.org/Participant",
    });
    assert_eq!(
        expression(&elm, "Participant"),
        json!({ "type": "SingletonFrom", "operand": subject })
    );
    let mut related = opioids();
    related["context"] = json!({ "type": "ExpressionRef", "name": "Index" });
    assert_eq!(expression(&elm, "Related"), related);

    // A Retrieve by value set, filtered by the policy's precision and by the shared functions.
    let item = json!({ "type": "AliasRef", "name": "A" });
    assert_eq!(
        expression(&elm, "Given"),
        json!({
            "type": "Query",
            "source": [{ "alias": "A", "expression": opioids() }],
            "where": { "type": "And", "operand": [
                { "type": "And", "operand": [
                    {
                        "type": "In",
                        "precision": "Minute",
                        "operand": [scoped("given"), parameter("Period")],
                    },
                    call("S", "Early", &item),
                ] },
                call("S", "Within", &item),
            ] },
        })
    );
    let morphine = json!({
        "type": "ToList",
        "operand": { "type": "CodeRef", "name": "Morphine" },
    });
    assert_eq!(
        expression(&elm, "Direct"),
        administrations("~", &morphine),
        "a direct-reference code"
    );

    // The implicit conversion where `>` needs a Quantity, and the explicit one in a `convert`.
    assert_eq!(
        expression(&elm, "Large")["where"],
        json!({
            "type": "Greater",
            "operand": [call("Clinic", "ToMilligrams", &scoped("dose")), mg(5)],
        })
    );
    assert_eq!(
        expression(&elm, "Described")["return"]["expression"],
        call("Clinic", "Describe", &scoped("dose"))
    );
    assert_eq!(
        semantic(&elm["library"]["statements"]["def"][3]["resultTypeSpecifier"]),
        json!({
            "type": "ListTypeSpecifier",
            "elementType": {
                "type": "NamedTypeSpecifier",
                "name": "{ClinicModel}Administration",
            },
        })
    );
}

#[test]
fn the_policy_reaches_the_shared_library_and_an_explicit_precision_holds() {
    let libraries = Libraries::new();
    let precision = |elm: &Value, name: &str| {
        let expression = expression(elm, name);
        let comparison = expression.get("where").unwrap_or(&expression);
        comparison["precision"].as_str().map(str::to_owned)
    };
    let minute = Some("Minute".to_owned());
    let day = Some("Day".to_owned());

    let compilation = libraries.compile("Root", &cache());
    let elm = root(&compilation);
    assert_eq!(precision(&elm, "Late"), minute);
    assert_eq!(precision(&elm, "LateThatDay"), day);

    // `Shared` has a comparison that takes the precision, so its ELM goes with this root. The
    // model has none, so what it compiles to as a root is what this one needs.
    let [shared] = &compilation.included[..] else {
        unreachable!("{:?}", compilation.included)
    };
    let [model] = &compilation.unchanged[..] else {
        unreachable!("{:?}", compilation.unchanged)
    };
    assert_eq!(
        (model.id.as_deref(), model.version.as_deref()),
        (Some("ClinicModel"), Some("1.0.0"))
    );
    let shared = json(shared);
    let identifier = &shared["library"]["identifier"];
    assert_eq!(*identifier, json!({ "id": "Shared", "version": "2.0.0" }));
    assert_eq!(precision(&shared, "Early"), minute);
    assert_eq!(precision(&shared, "EarlyThatDay"), day);

    // Only that precision differs from `Shared` as a root: a binding is the root's.
    let mut alone = root(&libraries.compile("Shared", &cache()));
    assert_eq!(precision(&alone, "Early"), None);
    let conversion = json!({ "type": "Property", "path": "dose",
        "source": { "type": "OperandRef", "name": "item" } });
    assert_eq!(
        expression(&alone, "Within"),
        json!({
            "type": "LessOrEqual",
            "operand": [call("CM", "ToMilligrams", &conversion), parameter("MaxDose")],
        })
    );
    assert_eq!(
        semantic(&alone["library"]["parameters"]["def"][1]["default"]),
        mg(10)
    );
    let defs = alone["library"]["statements"]["def"].as_array_mut();
    let early = defs.and_then(|defs| defs.iter_mut().find(|def| def["name"] == "Early"));
    early.expect("Early")["expression"]["precision"] = json!("Minute");
    assert_eq!(alone, shared);

    // Without the directive neither has a default, and nothing goes with the root.
    let local = libraries.edit("Root", POLICY, "");
    let compilation = local.compile("Root", &cache());
    assert_eq!(precision(&root(&compilation), "Late"), None);
    assert_eq!(compilation.included, []);
    assert_eq!(compilation.unchanged.len(), 2);
}

#[test]
fn private_declarations_stay_in_the_model_library() {
    let extended = |more: &str| Libraries::new().append("Root", more);
    extended("define function F(route Clinic.Route): 1").rejects(&[(
        Code::PrivateAccess,
        "Root",
        "Route",
    )]);
    // A value of the private type is usable, but its conversion is not.
    let route = "define function F(item Administration): item.dose.route";
    root(&extended(&format!("{route}.code")).compile("Root", &cache()));
    extended(&format!("{route} ~ Morphine")).rejects(&[(
        Code::NoMatchingOverload,
        "Root",
        "item.dose.route ~ Morphine",
    )]);
    // In its own Library it is.
    let own = "define function Same(route Route, code Code): route ~ code";
    root(
        &Libraries::new()
            .append("ClinicModel", own)
            .compile("Root", &cache()),
    );
}

#[test]
fn an_indirect_include_gives_no_type_context_or_conversion() {
    // `Shared` includes the model and this root does not.
    let indirect = |body: &str| {
        let mut libraries = Libraries::new();
        let text = format!("library Root include Shared version '2.0.0' called S {body}");
        libraries.0[2] = ("Root", text);
        libraries
    };
    let latest = "\ndefine function Latest(): First([CM.Administration])";
    indirect("define X: [Administration]").rejects(&[(
        Code::UnresolvedName,
        "Root",
        "Administration",
    )]);
    indirect("context Participant define X: 1").rejects(&[(
        Code::UnresolvedName,
        "Root",
        "Participant",
    )]);
    // A value whose type it cannot name still has its elements, and no conversion.
    let with = |body: &str| indirect(body).append("Shared", latest);
    root(&with("define X: S.Within(S.Latest())").compile("Root", &cache()));
    root(&with("define X: S.Latest().dose.amount").compile("Root", &cache()));
    with("define X: S.Latest().dose > 5 'mg'").rejects(&[(
        Code::NoMatchingOverload,
        "Root",
        "S.Latest().dose > 5 'mg'",
    )]);
}

/// The three Libraries, and further roots that share them and need something else of them: another
/// policy without a binding, and an error of their own.
fn many_roots() -> Libraries {
    let mut libraries = Libraries::new();
    let hours = "#DefaultComparisonPrecision: 'hour' override included libraries\n";
    let bind = " bind { Cutoff: end of Period, MaxDose: 5 'mg' }";
    let root = |name: &str| ROOT.replacen("Root", name, 1);
    let unbound = root("Hours").replacen(bind, "", 1);
    let broken = root("Broken");
    libraries.0.extend([
        ("Hours", format!("{hours}{unbound}")),
        (
            "Broken",
            format!("{POLICY}{broken}define X: [Clinic.Route]"),
        ),
    ]);
    libraries
}

#[test]
fn a_shared_cache_gives_what_a_clean_one_does_in_every_order() {
    let libraries = many_roots();
    let names: Vec<&str> = libraries.0.iter().map(|(name, _)| *name).collect();
    let clean: Vec<_> = names
        .iter()
        .map(|name| libraries.compile(name, &cache()))
        .collect();
    let failed: Vec<_> = (0..names.len())
        .filter(|&index| clean[index].has_errors())
        .collect();
    assert_eq!(failed, [4], "only `Broken` fails");
    // The roots need different ELM for `Shared`.
    let shared = |index: usize| clean[index].included.first();
    assert!(shared(2).is_some() && shared(3).is_some());
    assert_ne!(shared(2), shared(3));

    // Heap's algorithm: each order of the roots is one swap from the one before.
    let mut order: Vec<usize> = (0..names.len()).collect();
    let mut counters = vec![0; order.len()];
    let mut orders = vec![order.clone()];
    let mut at = 1;
    while at < order.len() {
        if counters[at] < at {
            order.swap(if at % 2 == 0 { 0 } else { counters[at] }, at);
            orders.push(order.clone());
            counters[at] += 1;
            at = 1;
        } else {
            counters[at] = 0;
            at += 1;
        }
    }
    assert_eq!(orders.len(), 120);
    for order in orders {
        let cache = cache();
        for &index in &order {
            let warm = libraries.compile(names[index], &cache);
            assert_eq!(warm, clean[index], "{} in {order:?}", names[index]);
        }
    }
    // Equal ELM is equal JSON too.
    let cache = cache();
    for (name, clean) in names.iter().zip(&clean) {
        libraries.compile(name, &cache);
        let warm = libraries.compile(name, &cache);
        let text = |c: &Compilation| -> Vec<String> {
            c.elm.iter().chain(&c.included).map(to_json).collect()
        };
        assert_eq!(text(&warm), text(clean), "{name}");
    }
}

#[test]
fn threads_that_share_a_cache_give_what_clean_ones_do() {
    let libraries = many_roots();
    let names: Vec<&str> = libraries.0.iter().map(|(name, _)| *name).collect();
    let clean: Vec<_> = names
        .iter()
        .map(|name| libraries.compile(name, &cache()))
        .collect();
    for _ in 0..20 {
        let (cache, barrier) = (&cache(), &Barrier::new(2 * names.len()));
        let libraries = &libraries;
        thread::scope(|scope| {
            for (name, expected) in names.iter().zip(&clean).cycle().take(2 * names.len()) {
                scope.spawn(move || {
                    barrier.wait();
                    assert_eq!(libraries.compile(name, cache), *expected, "{name}");
                });
            }
        });
    }
}

#[test]
fn an_error_in_any_library_fails_the_root_once_where_it_is() {
    let bad = "\ndefine Bad: 1 + 'a'";
    for name in ["ClinicModel", "Shared", "Root"] {
        let libraries = Libraries::new().append(name, bad);
        libraries.rejects(&[(Code::NoMatchingOverload, name, "1 + 'a'")]);
    }
    // An error in a declaration that the other Libraries use is not repeated where they use it.
    for (from, to, code, at) in [
        (
            "given DateTime",
            "given Nothing",
            Code::UnresolvedName,
            "Nothing",
        ),
        (
            "extends FHIR.Element",
            "extends FHIR.Nothing",
            Code::UnresolvedName,
            "FHIR.Nothing",
        ),
        (
            "of type Participant",
            "of type Nothing",
            Code::UnresolvedName,
            "Nothing",
        ),
        (
            "with key { id }",
            "with key { nothing }",
            Code::UnknownElement,
            "nothing",
        ),
        (
            "Quantity using ToMilligrams",
            "Quantity using Nothing",
            Code::UnresolvedName,
            "Nothing",
        ),
        (
            "code path medication",
            "code path given",
            Code::TypeMismatch,
            "given",
        ),
    ] {
        let libraries = Libraries::new().edit("ClinicModel", from, to);
        libraries.rejects(&[(code, "ClinicModel", at)]);
    }
    let libraries = Libraries::new().edit("Root", "end of Period, MaxDose", "'late', MaxDose");
    libraries.rejects(&[(Code::TypeMismatch, "Root", "'late'")]);
    let libraries = Libraries::new().edit("Root", "'2.0.0'", "'2.0.1'");
    let missing =
        "include Shared version '2.0.1' called S bind { Cutoff: end of Period, MaxDose: 5 'mg' }";
    libraries.rejects(&[(Code::LibraryNotFound, "Root", missing)]);
}

#[test]
fn a_checked_precision_that_differs_is_a_conflict_at_the_include() {
    let conflicting = Libraries::new()
        .edit("Root", "default included", "check included")
        .edit(
            "Shared",
            "library Shared",
            "#DefaultComparisonPrecision: 'day'\nlibrary Shared",
        );
    let include =
        "include Shared version '2.0.0' called S bind { Cutoff: end of Period, MaxDose: 5 'mg' }";
    conflicting.rejects(&[(Code::DirectivePrecisionConflict, "Root", include)]);
    // `override` resolves it, and `default` yields.
    for (policy, precision) in [("override", "Minute"), ("default", "Day")] {
        let resolved =
            conflicting
                .clone()
                .edit("Root", "check included", &format!("{policy} included"));
        let compilation = resolved.compile("Root", &cache());
        root(&compilation);
        let shared = match compilation.included.first() {
            Some(library) => json(library),
            None => root(&resolved.compile("Shared", &cache())),
        };
        assert_eq!(expression(&shared, "Early")["precision"], precision);
    }
}

/// Each construct is a version Diagnostic of its own, and nothing that uses one is another error.
#[test]
fn one_point_five_reports_each_construct_that_needs_two() {
    let libraries = Libraries::new();
    let compilation = libraries.compile("Root", &Cache::default());
    assert!(compilation.elm.is_none());
    let codes: Vec<_> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec![Code::LanguageVersionRequired; codes.len()]);
    let mut starts: Vec<(String, String)> = Vec::new();
    for (_, source, at) in libraries.found(&compilation) {
        let words: Vec<_> = at.split_whitespace().take(3).collect();
        starts.push((source, words.join(" ")));
    }
    let model = |at: &str| ("ClinicModel.cql".to_owned(), at.to_owned());
    let own = |at: &str| ("Root.cql".to_owned(), at.to_owned());
    assert_eq!(
        starts,
        [
            own("#DefaultComparisonPrecision: 'minute' default"),
            own("bind { Cutoff:"),
            model("type"),
            model("context"),
            model("type"),
            model("type"),
            model("type"),
            model("conversion"),
            model("conversion"),
            model("conversion"),
        ]
    );
}

#[test]
fn elm_without_optional_metadata_keeps_every_semantic_field() {
    let mut options = Options::default();
    options.language_version = LanguageVersion::V2_0;
    options.result_types = false;
    options.locators = false;
    options.local_ids = false;
    options.signatures = false;
    options.narrative = false;
    let bare = Cache::new(options);
    let libraries = Libraries::new();
    for name in ["ClinicModel", "Shared", "Root"] {
        let full = libraries.compile(name, &cache());
        let less = libraries.compile(name, &bare);
        assert_eq!(semantic(&root(&less)), semantic(&root(&full)), "{name}");
        assert_eq!(less.unchanged, full.unchanged);
        assert_eq!(less.included.len(), full.included.len());
        for (less, full) in less.included.iter().zip(&full.included) {
            assert_eq!(semantic(&json(less)), semantic(&json(full)), "{name}");
        }
        let text = to_json(less.elm.as_ref().expect("ELM"));
        for field in ["\"locator\"", "\"localId\"", "\"resultType", "\"s\":"] {
            assert!(!text.contains(field), "{name} has {field}");
        }
    }
}
