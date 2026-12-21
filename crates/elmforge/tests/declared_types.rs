//! Class types declared in CQL 2.0, through the public compile seam (#138).
//!
//! - `define type <name> [extends <base>] [{ <element> <type>, … }]` declares a class type, with
//!   every element of its base types (spec: 03-developersguide#defining-class-types).
//! - The Library is the model: its unqualified name is the model's name
//!   (03-developersguide#model-metadata). The ELM `Library.infoDefs` has a `ClassInfoDef` for each
//!   type (06-translationsemantics#declarations-1, 04-logicalspecification#classinfodef), and a
//!   reference to the type is a qualified name in the namespace `<Library>`.
//! - Types follow the rules of a Model Info's, and resolve in any order.
//!
//! The pinned translator has no 2.0 grammar, so these expectations are written from the
//! specification.
#![cfg(test)]

use std::fmt::Write as _;

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Severity, Source, compile, to_json,
};
use serde_json::{Value, json};

const FHIR: &str = r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" name="FHIR" version="4.0.1"
    url="http://hl7.org/fhir">
  <typeInfo xsi:type="SimpleTypeInfo" name="uri" baseType="System.String"/>
  <typeInfo xsi:type="ClassInfo" name="Resource" baseType="System.Any">
    <element name="id" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Patient" baseType="FHIR.Resource" retrievable="true">
    <element name="birthDate" elementType="System.Date"/></typeInfo>
</modelInfo>"#;

/// Has no types.
const EMPTY: &str = r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1" name="Empty" version="1"
    url="urn:empty"/>"#;

/// Serves `FHIR`, `Empty`, and the given Libraries.
struct Sources(Vec<(&'static str, &'static str)>);

impl Resolver for Sources {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        match request.name {
            "FHIR" => Some(Source::new("FHIR.xml", FHIR)),
            "Empty" => Some(Source::new("Empty.xml", EMPTY)),
            _ => None,
        }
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

fn run_with(options: Options, text: &str) -> Compilation {
    let source = Source::new("Test.cql", text);
    compile(&source, &Sources(Vec::new()), &Cache::new(options))
}

fn run(version: LanguageVersion, text: &str) -> Compilation {
    run_with(options(version), text)
}

#[track_caller]
fn json_of(compilation: &Compilation) -> Value {
    assert_eq!(compilation.diagnostics, []);
    let elm = compilation.elm.as_ref().expect("ELM without errors");
    serde_json::from_str(&to_json(elm)).expect("ELM JSON")
}

/// The ELM of `body` in the Library `Test`, which must compile under 2.0 without a Diagnostic.
#[track_caller]
fn elm(body: &str) -> Value {
    json_of(&run(
        LanguageVersion::V2_0,
        &format!("library Test\n{body}"),
    ))
}

/// Each Diagnostic's code, severity, and the text it points at.
fn found<'a>(text: &'a str, compilation: &Compilation) -> Vec<(Code, Severity, &'a str)> {
    let diagnostics = compilation.diagnostics.iter();
    diagnostics
        .map(|d| (d.code, d.severity, &text[d.span.range()]))
        .collect()
}

/// Compiles `body` under 2.0 and checks that it gets exactly these errors, by code and text, and
/// no ELM.
#[track_caller]
fn rejects(body: &str, expected: &[(Code, &str)]) -> Compilation {
    let text = format!("library Test\n{body}");
    let compilation = run(LanguageVersion::V2_0, &text);
    assert!(compilation.elm.is_none());
    let expected: Vec<_> = expected
        .iter()
        .map(|&(code, at)| (code, Severity::Error, at))
        .collect();
    assert_eq!(
        found(&text, &compilation),
        expected,
        "{:?}",
        compilation.diagnostics
    );
    compilation
}

/// Where the one Diagnostic starts, and each of its labels, in the text after the header.
fn places(body: &str, compilation: &Compilation) -> (usize, Vec<usize>) {
    let offset = "library Test\n".len();
    let [diagnostic] = compilation.diagnostics.as_slice() else {
        unreachable!("one Diagnostic for {body}")
    };
    let labels = diagnostic.labels.iter();
    (
        diagnostic.span.range().start - offset,
        labels.map(|l| l.span.range().start - offset).collect(),
    )
}

fn named<'a>(elm: &'a Value, section: &str, name: &str) -> &'a Value {
    elm["library"][section]["def"]
        .as_array()
        .and_then(|defs| defs.iter().find(|def| def["name"] == name))
        .expect("a declaration of that name")
}

fn statement<'a>(elm: &'a Value, name: &str) -> &'a Value {
    named(elm, "statements", name)
}

/// `value` without locators, `localId`s, annotations, result types, and empty lists.
fn semantic(value: &Value) -> Value {
    match value {
        Value::Object(fields) => fields
            .iter()
            .filter(|(key, field)| {
                !matches!(
                    key.as_str(),
                    "localId"
                        | "locator"
                        | "annotation"
                        | "resultTypeName"
                        | "resultTypeSpecifier"
                        | "signature"
                ) && !field.as_array().is_some_and(Vec::is_empty)
            })
            .map(|(key, field)| (key.clone(), semantic(field)))
            .collect(),
        Value::Array(items) => items.iter().map(semantic).collect(),
        other => other.clone(),
    }
}

fn named_type(name: &str) -> Value {
    json!({ "type": "NamedTypeSpecifier", "name": name })
}

fn system(name: &str) -> String {
    format!("{{urn:hl7-org:elm-types:r1}}{name}")
}

#[test]
fn a_type_is_a_class_info_def_in_the_model_of_its_library() {
    let elm = elm("using FHIR\n\
         define public type Dose extends System.Any {\n\
           amount System.Decimal,\n\
           units List<String>,\n\
           period Interval<DateTime>,\n\
           by Choice<FHIR.Patient, Site>,\n\
           detail Tuple { note String },\n\
           parts List<Dose>\n\
         }\n\
         define type Site\n\
         define type Person extends FHIR.Patient { alias String }");
    assert_eq!(
        semantic(&elm["library"]["infoDefs"]),
        json!({ "def": [
            {
                "type": "ClassInfoDef",
                "namespace": "Test",
                "name": "Dose",
                "baseTypeSpecifier": named_type(&system("Any")),
                "element": [
                    { "name": "amount", "elementTypeSpecifier": named_type(&system("Decimal")) },
                    { "name": "units", "elementTypeSpecifier": {
                        "type": "ListTypeSpecifier",
                        "elementType": named_type(&system("String")),
                    } },
                    { "name": "period", "elementTypeSpecifier": {
                        "type": "IntervalTypeSpecifier",
                        "pointType": named_type(&system("DateTime")),
                    } },
                    { "name": "by", "elementTypeSpecifier": {
                        "type": "ChoiceTypeSpecifier",
                        "choice": [
                            named_type("{http://hl7.org/fhir}Patient"),
                            named_type("{Test}Site"),
                        ],
                    } },
                    { "name": "detail", "elementTypeSpecifier": {
                        "type": "TupleTypeSpecifier",
                        "element": [
                            { "name": "note", "elementType": named_type(&system("String")) },
                        ],
                    } },
                    { "name": "parts", "elementTypeSpecifier": {
                        "type": "ListTypeSpecifier",
                        "elementType": named_type("{Test}Dose"),
                    } },
                ],
            },
            {
                "type": "ClassInfoDef",
                "namespace": "Test",
                "name": "Site",
                "baseTypeSpecifier": named_type(&system("Any")),
            },
            {
                "type": "ClassInfoDef",
                "namespace": "Test",
                "name": "Person",
                "baseTypeSpecifier": named_type("{http://hl7.org/fhir}Patient"),
                "element": [
                    { "name": "alias", "elementTypeSpecifier": named_type(&system("String")) },
                ],
            },
        ] })
    );
    // A Library is referred to by an `include`, never a `using`, so it is no `UsingDef`.
    let usings = elm["library"]["usings"]["def"].as_array().expect("usings");
    let usings: Vec<_> = usings.iter().map(|def| &def["localIdentifier"]).collect();
    assert_eq!(usings, ["System", "FHIR"]);
}

#[test]
fn declared_types_resolve_in_parameters_selectors_and_property_access() {
    // Every type is used before it is declared, and `Person` extends a later one.
    let elm = elm("using FHIR\n\
         parameter P Person\n\
         define Made: Person { id: 'p', birthDate: @2000-01-01, kin: { Kin { name: 'k' } } }\n\
         define Kin: P.kin.name\n\
         define Born: Made.birthDate\n\
         define Id: Test.Person { id: 'q' }.id\n\
         define type Person extends Base { kin List<Kin> }\n\
         define type Base extends FHIR.Patient\n\
         define type Kin { name String }");
    assert_eq!(
        semantic(named(&elm, "parameters", "P")),
        json!({
            "name": "P",
            "accessLevel": "Public",
            "parameterTypeSpecifier": named_type("{Test}Person"),
        })
    );
    assert_eq!(
        named(&elm, "parameters", "P")["resultTypeName"],
        "{Test}Person"
    );
    let made = statement(&elm, "Made");
    assert_eq!(made["resultTypeName"], "{Test}Person");
    let instance = &made["expression"];
    assert_eq!(instance["type"], "Instance");
    assert_eq!(instance["classType"], "{Test}Person");
    assert_eq!(instance["element"][0]["name"], "id");
    let kin = &instance["element"][2]["value"]["element"][0];
    assert_eq!(kin["classType"], "{Test}Kin");
    // The inherited elements keep the types their classes give them.
    let born = &statement(&elm, "Born")["expression"];
    assert_eq!(
        semantic(born),
        json!({
            "type": "Property",
            "path": "birthDate",
            "source": { "type": "ExpressionRef", "name": "Made" },
        })
    );
    assert_eq!(born["resultTypeName"], system("Date"));
    assert_eq!(
        statement(&elm, "Id")["expression"]["resultTypeName"],
        system("String")
    );
    assert_eq!(
        statement(&elm, "Kin")["resultTypeSpecifier"]["elementType"]["name"],
        system("String")
    );
}

#[test]
fn declared_types_follow_subtyping_in_calls_and_type_tests() {
    let elm = elm("using FHIR\n\
         define function F(value FHIR.Resource): 1\n\
         define function F(value Child): 'child'\n\
         define G: F(Child { id: 'x' })\n\
         define H: F(Parent { id: 'x' })\n\
         define I: (Grandchild { id: 'x' } as Parent) is Child\n\
         define J: { Child { id: 'a' }, Parent { id: 'b' } }\n\
         define K: if true then Child { id: 'a' } else Parent { id: 'b' }\n\
         define L: Child { id: 'a' } = Child { id: 'a' }\n\
         define type Grandchild extends Child\n\
         define type Child extends Parent\n\
         define type Parent extends FHIR.Resource");
    let result = |name| &statement(&elm, name)["resultTypeName"];
    // An exact match wins, and a base type accepts the rest.
    assert_eq!(result("G"), &system("String"));
    assert_eq!(result("H"), &system("Integer"));
    assert_eq!(
        statement(&elm, "G")["expression"]["signature"][0]["name"],
        "{Test}Child"
    );
    let test = &statement(&elm, "I")["expression"];
    assert_eq!(test["type"], "Is");
    assert_eq!(test["operand"]["asTypeSpecifier"]["name"], "{Test}Parent");
    assert_eq!(
        statement(&elm, "J")["resultTypeSpecifier"]["elementType"]["name"],
        "{Test}Parent"
    );
    assert_eq!(result("K"), "{Test}Parent");
    assert_eq!(statement(&elm, "L")["expression"]["type"], "Equal");
}

#[test]
fn a_type_inherits_the_elements_of_a_system_class() {
    let elm = elm(
        "define type Dose extends System.Quantity { route String }\n\
         define D: Dose { value: 1.0, unit: 'mg', route: 'oral' }\n\
         define V: D.value\n\
         define C: D.children()\n\
         define S: D + 1 'mg'",
    );
    assert_eq!(statement(&elm, "V")["resultTypeName"], system("Decimal"));
    assert_eq!(statement(&elm, "S")["resultTypeName"], system("Quantity"));
    let children = &statement(&elm, "C")["resultTypeSpecifier"]["elementType"];
    let names: Vec<_> = children["choice"]
        .as_array()
        .expect("a choice")
        .iter()
        .map(|choice| &choice["name"])
        .collect();
    assert_eq!(names, [&system("Decimal"), &system("String")]);
    rejects(
        "define type Dose extends System.Quantity { unit String }",
        &[(Code::ElementRedeclared, "unit")],
    );
    rejects(
        "define type Dose extends Quantity\ndefine X: Dose { unit: 'mg' }.route",
        &[(Code::UnknownElement, "route")],
    );
}

#[test]
fn an_own_type_hides_a_system_type_and_is_ambiguous_with_a_used_models() {
    // As with any declared model, System never makes a name ambiguous (ADR 0008).
    let elm = elm("parameter P Quantity\nparameter Q System.Quantity\n\
         define type Quantity { value System.Decimal, unit System.String }");
    let ty = |name| &named(&elm, "parameters", name)["resultTypeName"];
    assert_eq!(ty("P"), "{Test}Quantity");
    assert_eq!(ty("Q"), &system("Quantity"));

    let compilation = rejects(
        "using FHIR\nparameter P Patient\ndefine type Patient extends FHIR.Patient",
        &[(Code::AmbiguousTypeName, "Patient")],
    );
    assert_eq!(
        compilation.diagnostics[0].notes,
        ["it may be `Test.Patient`", "it may be `FHIR.Patient`"]
    );
}

#[test]
fn a_qualifier_picks_between_an_own_type_and_a_used_models() {
    let elm = elm(
        "using FHIR\nparameter P Test.Patient\nparameter Q FHIR.Patient\n\
         define type Patient extends FHIR.Patient",
    );
    let ty = |name| &named(&elm, "parameters", name)["resultTypeName"];
    assert_eq!(ty("P"), "{Test}Patient");
    assert_eq!(ty("Q"), "{http://hl7.org/fhir}Patient");
}

#[test]
fn a_declared_name_may_be_qualified() {
    // The Library's own name is its namespace; any other qualifier is part of the type's name, as
    // in the FHIR Model Info's `Patient.Contact`.
    let elm = elm("parameter A Person\nparameter B Person.Contact\n\
         parameter C Test.Person.Contact\n\
         define type Test.Person\ndefine type Person.Contact { name String }\n\
         define N: Person.Contact { name: 'n' }.name");
    let ty = |name| &named(&elm, "parameters", name)["resultTypeName"];
    assert_eq!(ty("A"), "{Test}Person");
    assert_eq!(ty("B"), "{Test}Person.Contact");
    assert_eq!(ty("C"), "{Test}Person.Contact");
    let contact = named(&elm, "infoDefs", "Person.Contact");
    assert_eq!(contact["namespace"], "Test");
    rejects(
        "define type Person\ndefine type Test.Person",
        &[(Code::DuplicateName, "Test.Person")],
    );
}

#[test]
fn a_label_and_an_identifier_come_from_clauses_or_tags() {
    let elm = elm("parameter P \"Adverse Event\"\nparameter Q Other\n\
         define type AdverseEvent { event String } label \"Adverse Event\" \
         identifier 'http://example.org/ae'\n\
         /*\n@identifier: http://example.org/other\n@label: Another One\n@retrievable: false\n*/\n\
         define type Other\n\
         define X: \"Another One\" {:}");
    let event = named(&elm, "infoDefs", "AdverseEvent");
    assert_eq!(event["label"], "Adverse Event");
    assert_eq!(event["identifier"], "http://example.org/ae");
    let other = named(&elm, "infoDefs", "Other");
    assert_eq!(other["label"], "Another One");
    assert_eq!(other["identifier"], "http://example.org/other");
    // The tags stay tags too.
    let tags = &other["annotation"][0]["t"];
    assert_eq!(
        tags[0],
        json!({ "name": "identifier", "value": "http://example.org/other" })
    );
    assert_eq!(
        named(&elm, "parameters", "P")["resultTypeName"],
        "{Test}AdverseEvent"
    );
    assert_eq!(statement(&elm, "X")["resultTypeName"], "{Test}Other");

    rejects(
        "/* @label: One */\ndefine type T label Two",
        &[(Code::TypeMetadataInvalid, "@label")],
    );
    rejects(
        "/* @identifier */\ndefine type T",
        &[(Code::TypeMetadataInvalid, "@identifier")],
    );
}

#[test]
fn a_missing_base_is_reported_once() {
    let missing = "parameter P Child\n\
                   define X: P.anything\n\
                   define type Child extends Parent { a String }\n\
                   define type Parent extends Nothing { a String }";
    rejects(missing, &[(Code::UnresolvedName, "Nothing")]);
    rejects(
        "define type Child extends Other.Thing",
        &[(Code::UnresolvedName, "Other")],
    );
    rejects(
        "define type Child extends Test.Thing",
        &[(Code::UnresolvedName, "Test.Thing")],
    );
    rejects(
        "using FHIR\ndefine type A extends System.String\ndefine type B extends FHIR.uri",
        &[
            (Code::TypeMismatch, "System.String"),
            (Code::TypeMismatch, "FHIR.uri"),
        ],
    );
}

#[test]
fn cyclic_inheritance_is_reported_once_with_its_chain() {
    let itself = "define type A extends A { a String }\ndefine X: A { b: 1 }.c";
    let compilation = rejects(itself, &[(Code::CircularReference, "A")]);
    assert_eq!(places(itself, &compilation), (22, vec![]));

    // `D` leads into the cycle without being on it, and no use of any of them is reported.
    let longer = "define type D extends C\n\
                  define type A extends B\n\
                  define type B extends C\n\
                  define type C extends A\n\
                  define X: D { a: 1 }.b + C { :}";
    let compilation = rejects(longer, &[(Code::CircularReference, "B")]);
    assert_eq!(places(longer, &compilation), (46, vec![70, 94]));
}

#[test]
fn long_inheritance_chains_and_cycles_do_not_overflow() {
    let count = 5_000;
    let mut chain = String::from("library Test\ndefine X: T0 { last: 1 }.last\n");
    for index in 0..count {
        writeln!(chain, "define type T{index} extends T{}", index + 1).expect("a String");
    }
    let whole = format!("{chain}define type T{count} {{ last Integer }}");
    let compilation = run(LanguageVersion::V2_0, &whole);
    let elm = json_of(&compilation);
    assert_eq!(statement(&elm, "X")["resultTypeName"], system("Integer"));

    let round = format!("{chain}define type T{count} extends T0");
    let compilation = run(LanguageVersion::V2_0, &round);
    assert_eq!(
        found(&round, &compilation),
        [(Code::CircularReference, Severity::Error, "T1")]
    );
}

#[test]
fn duplicate_types_and_redeclared_elements_are_reported() {
    let twice = "define type A { a String }\ndefine type A { b Nothing }\ndefine X: A { a: 'a' }";
    let text = format!("library Test\n{twice}");
    let compilation = run(LanguageVersion::V2_0, &text);
    // The first keeps the name, and the second is still checked.
    assert_eq!(
        found(&text, &compilation),
        [
            (Code::DuplicateName, Severity::Error, "A"),
            (Code::UnresolvedName, Severity::Error, "Nothing"),
        ]
    );
    rejects(
        "define type A { a String, a Integer }",
        &[(Code::DuplicateName, "a")],
    );

    // Even with the same type, and even through several levels.
    let redeclared = "define type Child extends Middle { a String, b String }\n\
                      define type Middle extends Top\n\
                      define type Top { a String }";
    let compilation = rejects(redeclared, &[(Code::ElementRedeclared, "a")]);
    let at = |needle: &str| redeclared.find(needle).expect("in the source");
    assert_eq!(
        places(redeclared, &compilation),
        (at("a String, b"), vec![at("a String }")])
    );
    let external = "using FHIR\ndefine type Child extends FHIR.Patient { id String }";
    let compilation = rejects(external, &[(Code::ElementRedeclared, "id")]);
    let label = &compilation.diagnostics[0].labels[0].span;
    assert_eq!(label.source.as_str(), "FHIR.xml");

    // An element is redeclared only under its own name: these are different elements.
    elm("define type Child extends Top { A String }\ndefine type Top { a String }");
}

#[test]
fn types_have_a_namespace_apart_from_definitions() {
    let elm = elm("define Dose: Dose { a: 1 }\ndefine function Dose(): 2\n\
         define type Dose { a Integer }\ndefine A: Dose.a + Dose()");
    assert_eq!(statement(&elm, "Dose")["resultTypeName"], "{Test}Dose");
    assert_eq!(statement(&elm, "A")["resultTypeName"], system("Integer"));
}

#[test]
fn an_element_with_an_unknown_type_is_reported_at_the_type_only() {
    rejects(
        "define type A { a Nothing, b List<Missing> }\ndefine X: A { a: 1 }.a + 1",
        &[
            (Code::UnresolvedName, "Nothing"),
            (Code::UnresolvedName, "Missing"),
        ],
    );
}

#[test]
fn syntax_errors_stay_in_their_type() {
    // `code` and `parameter` start declarations elsewhere, and are element names here.
    let elm = elm(
        "define type T {\n  code Code,\n  parameter String,\n  type String\n}\n\
         define X: T { type: 'a' }.type",
    );
    assert_eq!(statement(&elm, "X")["resultTypeName"], system("String"));
    rejects(
        "define type T {\n  a String;\n  code Code,\n  parameter String\n}\ndefine X: T { a: 1 }",
        &[
            (Code::InvalidCharacter, ";"),
            (Code::UnexpectedToken, "code"),
        ],
    );
    rejects("define type T { }", &[(Code::UnexpectedToken, "}")]);
    rejects(
        "define type T extends List<Integer>",
        &[(Code::UnexpectedToken, "List")],
    );
    rejects(
        "define type T { a String\ndefine X: T { a: 1 } + nothing",
        &[
            (Code::UnexpectedToken, "define"),
            (Code::UnresolvedName, "nothing"),
        ],
    );
}

#[test]
fn retrieve_and_context_metadata_is_reported_as_unsupported() {
    for (clause, at) in [
        ("retrievable", "retrievable"),
        ("label L identifier 'i' retrievable", "retrievable"),
        ("primary code path code", "primary"),
        ("related to Patient by { subject }", "related"),
    ] {
        rejects(
            &format!("parameter P T\ndefine type T {{ code Code }} {clause}"),
            &[(Code::Unsupported, at)],
        );
    }
    rejects(
        "/*\n@retrievable: true\n@primaryCodePath: code\n*/\ndefine type T { code Code }",
        &[
            (Code::Unsupported, "@retrievable"),
            (Code::Unsupported, "@primaryCodePath"),
        ],
    );
    rejects(
        "define type T extends FHIR.Patient\ndefine X: [T]",
        &[(Code::UnresolvedName, "FHIR")],
    );
    rejects(
        "using FHIR\ndefine X: [T]\ndefine type T extends FHIR.Patient",
        &[(Code::NotRetrievable, "T")],
    );

    let text = "/*\n@targetUrl: http://hl7.org/fhir\n@targetQualifier: m\n*/\n\
                library Test\ndefine type T";
    assert_eq!(
        found(text, &run(LanguageVersion::V2_0, text)),
        [
            (Code::Unsupported, Severity::Error, "@targetUrl"),
            (Code::Unsupported, Severity::Error, "@targetQualifier"),
        ]
    );
}

#[test]
fn a_private_type_is_for_its_own_library() {
    let shared = "library Shared\n\
                  define private type Hidden { a Integer }\n\
                  define type Shown { a Integer }\n\
                  define H: Hidden { a: 1 }.a";
    let compile_root = |text: &str| {
        let cache = Cache::new(options(LanguageVersion::V2_0));
        let libraries = Sources(vec![("Shared", shared)]);
        compile(&Source::new("Root.cql", text), &libraries, &cache)
    };
    // `ClassInfoDef` has no access level, so ELM does not tell the two apart.
    let elm = json_of(&run(LanguageVersion::V2_0, shared));
    for name in ["Hidden", "Shown"] {
        assert_eq!(named(&elm, "infoDefs", name).get("accessLevel"), None);
    }
    json_of(&compile_root(
        "library Root\ninclude Shared\ndefine X: Shared.H",
    ));

    for (name, code, at) in [
        ("Hidden", Code::PrivateAccess, "Hidden"),
        ("Shown", Code::Unsupported, "Shared.Shown"),
        ("Neither", Code::UnresolvedName, "Shared"),
    ] {
        let text = format!("library Root include Shared\nparameter P Shared.{name}");
        let compilation = compile_root(&text);
        let [diagnostic] = compilation.diagnostics.as_slice() else {
            unreachable!("one Diagnostic: {:?}", compilation.diagnostics)
        };
        assert_eq!(diagnostic.code, code);
        let start = diagnostic.span.range().start;
        assert_eq!(start, text.rfind(at).expect("in the source"), "{name}");
    }
}

#[test]
fn a_constraint_tag_does_not_apply_to_a_type() {
    rejects(
        "/* @constraint: error */\ndefine type T",
        &[(Code::ConstraintInvalid, "@constraint")],
    );
}

#[test]
fn one_point_five_reports_the_version_and_keeps_the_words() {
    let text = "library Test\n\
                parameter P Dose\n\
                define private type Dose extends Quantity {\n  code Code,\n  parameter String\n}\n\
                define X: P.code";
    let compilation = run(LanguageVersion::V1_5, text);
    assert!(compilation.elm.is_none());
    assert_eq!(
        found(text, &compilation),
        [(Code::LanguageVersionRequired, Severity::Error, "type")]
    );

    // `type`, `extends`, `label` and the others stay ordinary identifiers.
    let words = "library Test\n\
                 parameter label Integer\n\
                 define type: 1\n\
                 define private extends: type + label\n\
                 define identifier: Tuple { primary: 1, related: extends }\n\
                 define retrievable: from ({ 1 }) path return path + identifier.primary\n\
                 define function key(primary Integer): primary + type";
    let one = run(LanguageVersion::V1_5, words);
    let elm = json_of(&one);
    assert_eq!(statement(&elm, "type")["expression"]["value"], "1");
    assert_eq!(elm["library"].get("infoDefs"), None);
    // And quoted, they compile to the same ELM under 2.0.
    let mut plain = options(LanguageVersion::V2_0);
    plain.narrative = false;
    plain.locators = false;
    let quoted = words
        .replace("parameter label", "parameter \"label\"")
        .replace("define type", "define \"type\"")
        .replace("private extends", "private \"extends\"")
        .replace("define identifier", "define \"identifier\"")
        .replace("define retrievable", "define \"retrievable\"")
        .replace(") path", ") \"path\"");
    let two = run_with(plain.clone(), &quoted);
    plain.language_version = LanguageVersion::V1_5;
    assert_eq!(json_of(&two), json_of(&run_with(plain, words)));

    // Under 2.0, `define type:` asks for the quotes.
    rejects("define type: 1", &[(Code::UnexpectedToken, "type")]);
}

#[test]
fn a_library_without_types_has_no_info_defs() {
    let text = "library Test\nusing FHIR\nparameter P FHIR.Patient\ndefine X: P.birthDate";
    let two = run(LanguageVersion::V2_0, text);
    let one = run(LanguageVersion::V1_5, text);
    let bytes = |c: &Compilation| to_json(c.elm.as_ref().expect("ELM"));
    assert_eq!(bytes(&two), bytes(&one));
    assert!(!bytes(&two).contains("infoDefs"));
}

#[test]
fn metadata_and_narrative_cover_the_declaration() {
    let text = "library Test\n// A dose.\ndefine type Dose extends Base { amount List<Decimal> }\n\
                define type Base";
    let elm = json_of(&run(LanguageVersion::V2_0, text));
    let dose = named(&elm, "infoDefs", "Dose");
    assert_eq!(dose["locator"], "3:1-3:54");
    assert_eq!(dose["baseTypeSpecifier"]["locator"], "3:26-3:29");
    let amount = &dose["element"][0];
    assert_eq!(amount["locator"], "3:33-3:52");
    assert_eq!(amount["elementTypeSpecifier"]["locator"], "3:40-3:52");
    let r = |node: &Value| node["localId"].clone();
    // The header comment is outside the declaration's own span, as for every declaration.
    assert_eq!(
        dose["annotation"][0]["s"],
        json!({ "value": ["// A dose.\n", { "r": r(dose), "value": [
            "define type Dose extends ",
            { "r": r(&dose["baseTypeSpecifier"]), "value": ["Base"] },
            " { ",
            { "r": r(amount), "value": [
                "amount ",
                { "r": r(&amount["elementTypeSpecifier"]), "value": [
                    "List<",
                    {
                        "r": r(&amount["elementTypeSpecifier"]["elementType"]),
                        "value": ["Decimal"],
                    },
                    ">",
                ] },
            ] },
            " }",
        ] }] })
    );
    // The base that is not written has no source.
    let base = named(&elm, "infoDefs", "Base");
    assert_eq!(base["baseTypeSpecifier"].get("locator"), None);
}

#[test]
fn elm_without_optional_metadata_keeps_the_semantic_fields() {
    let text = "library Test\n/* @label: The Dose */\n\
                define type Dose extends System.Quantity { route List<String> }";
    let mut bare = options(LanguageVersion::V2_0);
    bare.result_types = false;
    bare.locators = false;
    bare.local_ids = false;
    bare.signatures = false;
    bare.narrative = false;
    let elm = json_of(&run_with(bare, text));
    assert_eq!(
        elm["library"]["infoDefs"],
        json!({ "def": [{
            "type": "ClassInfoDef",
            "namespace": "Test",
            "name": "Dose",
            "label": "The Dose",
            "annotation": [{
                "type": "Annotation",
                "t": [{ "name": "label", "value": "The Dose" }],
            }],
            "baseTypeSpecifier": {
                "type": "NamedTypeSpecifier", "name": system("Quantity"), "annotation": [],
            },
            "element": [{
                "name": "route",
                "annotation": [],
                "elementTypeSpecifier": {
                    "type": "ListTypeSpecifier",
                    "annotation": [],
                    "elementType": {
                        "type": "NamedTypeSpecifier", "name": system("String"), "annotation": [],
                    },
                },
            }],
            "contextRelationship": [],
            "targetContextRelationship": [],
        }] })
    );
}

#[test]
fn a_shared_cache_gives_the_same_elm_in_any_order() {
    // Two versions of one Library, whose type `T` differs, and an edit that moves it.
    let texts = [
        "library Test\ndefine type T { a String }\ndefine X: T { a: 'x' }.a",
        "library Test\ndefine type T { a Integer }\ndefine X: T { a: 1 }.a",
        "library Test\n\n// Moved.\ndefine type T { a String }\ndefine X: T { a: 'x' }.a",
    ];
    let sources = Sources(Vec::new());
    let fresh: Vec<Value> = texts
        .iter()
        .map(|text| json_of(&run(LanguageVersion::V2_0, text)))
        .collect();
    let cache = Cache::new(options(LanguageVersion::V2_0));
    for index in [0, 1, 2, 1, 0] {
        let source = Source::new("Test.cql", texts[index]);
        let compilation = compile(&source, &sources, &cache);
        assert_eq!(json_of(&compilation), fresh[index], "{index}");
    }
}

/// What a host sees of a compile: its Diagnostics and its ELM.
fn outcome(compilation: &Compilation) -> (Vec<elmforge::Diagnostic>, Option<String>) {
    (
        compilation.diagnostics.clone(),
        compilation.elm.as_ref().map(to_json),
    )
}

#[test]
fn a_shared_cache_never_changes_what_another_text_of_the_library_gives() {
    // Each differs from another in one thing that the names in `T` resolve by.
    let bodies = [
        // Another declaration fails, is missing, is there, is there twice, or has another type.
        "define type T { a String }\ndefine type String {}",
        "define type T { a String }",
        "define type T { a String }\ndefine type String { b Integer }",
        "define type T { a String }\ndefine type String { b Integer }\ndefine type String",
        "define type T { a String }\ndefine type String { b Integer }\ndefine type String {}",
        "define type T { a String }\ndefine type String { b Decimal }",
        "define type T { a String }\ndefine type S label String",
        // So does the base.
        "define type T extends Quantity { a String }\ndefine type Quantity {}",
        "define type T extends Quantity { a String }",
        "define type T extends Quantity { a String }\ndefine type Quantity extends T",
        "define type T extends Quantity { a String }\ndefine type Quantity { b Integer }",
        // The models differ.
        "define type T { a Patient }",
        "using FHIR\ndefine type T { a Patient }",
        "using FHIR called M\ndefine type T { a Patient }",
        "using Missing\ndefine type T { a Patient }",
        "using FHIR\ndefine type T { a Patient }\ndefine type Patient {}",
        "using Empty called M\ndefine type T { a M.Patient }",
        "using FHIR called M\ndefine type T { a M.Patient }",
        "using Empty called M\nusing FHIR called N\ndefine type T { a M.Patient }",
        "using FHIR called M\nusing Empty called N\ndefine type T { a M.Patient }",
        // Only a tag differs.
        "define type T { /* @prohibited: true */ a String }",
        "define type T { /* @prohibited: false */ a String }",
        "/* @label: String */\ndefine type T { a String }",
    ];
    let texts: Vec<Source> = bodies
        .iter()
        .map(|body| {
            let (usings, types) = body.split_at(
                body.find("\ndefine")
                    .map_or(0, |at| if body.starts_with("using") { at + 1 } else { 0 }),
            );
            let text = format!("library Test\n{usings}parameter P T\n{types}\ndefine X: P.a");
            Source::new("Test.cql", text)
        })
        .collect();
    let sources = Sources(Vec::new());
    let new_cache = || Cache::new(options(LanguageVersion::V2_0));
    let clean: Vec<_> = texts
        .iter()
        .map(|text| outcome(&compile(text, &sources, &new_cache())))
        .collect();
    // The issue is a valid text after an invalid one, and the reverse: there are both.
    assert!(clean[0].1.is_none() && clean[1].1.is_some());
    for (first, before) in texts.iter().enumerate() {
        for (second, text) in texts.iter().enumerate() {
            let cache = new_cache();
            compile(before, &sources, &cache);
            let after = outcome(&compile(text, &sources, &cache));
            assert_eq!(after, clean[second], "{second} after {first}");
        }
    }
    let cache = new_cache();
    for index in (0..texts.len()).chain((0..texts.len()).rev()) {
        let compilation = compile(&texts[index], &sources, &cache);
        assert_eq!(outcome(&compilation), clean[index], "{index}");
    }
}

#[test]
fn an_included_library_is_not_changed_by_an_invalid_text_of_it() {
    let shared = "library Shared\ndefine type T { a String }\ndefine H: T { a: 'x' }";
    let root = Source::new(
        "Root.cql",
        "library Root\ninclude Shared\ndefine X: Shared.H.a",
    );
    let sources = Sources(vec![("Shared", shared)]);
    let cache = Cache::new(options(LanguageVersion::V2_0));
    let invalid = Source::new("Shared.cql", format!("{shared}\ndefine type String {{}}"));
    assert!(compile(&invalid, &sources, &cache).elm.is_none());
    let clean = Cache::new(options(LanguageVersion::V2_0));
    assert_eq!(
        outcome(&compile(&root, &sources, &cache)),
        outcome(&compile(&root, &sources, &clean))
    );
    json_of(&compile(&root, &sources, &cache));
}

#[test]
fn threads_that_share_a_cache_never_see_a_type_that_is_not_resolved() {
    let mut valid = String::from("library Test\nparameter P T0\ndefine X: P.last\n");
    for index in 0..200 {
        writeln!(
            valid,
            "define type T{index} extends T{} {{ e{index} List<T{index}> }}",
            index + 1
        )
        .expect("a String");
    }
    valid.push_str("define type T200 { last String }");
    // `T100` fails, so every type before it does.
    let invalid = valid.replace("e100 List<T100>", "");
    let texts = [valid, invalid].map(|text| Source::new("Test.cql", text));
    let sources = Sources(Vec::new());
    let clean = texts.each_ref().map(|text| {
        let cache = Cache::new(options(LanguageVersion::V2_0));
        outcome(&compile(text, &sources, &cache))
    });
    assert!(clean[0].1.is_some() && clean[1].1.is_none());
    for _ in 0..10 {
        let cache = Cache::new(options(LanguageVersion::V2_0));
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let (cache, start, texts, clean) = (&cache, &start, &texts, &clean);
                scope.spawn(move || {
                    let index = usize::from(thread % 4 == 3);
                    let sources = Sources(Vec::new());
                    start.wait();
                    let compilation = compile(&texts[index], &sources, cache);
                    assert_eq!(outcome(&compilation), clean[index]);
                });
            }
        });
    }
}

#[test]
fn a_second_value_for_an_element_is_reported() {
    for (body, at) in [
        (
            "define type T { a Integer }\ndefine X: T { a: 1, a: 2, a: 3 }",
            vec!["a", "a"],
        ),
        (
            "define X: System.Quantity { value: 1.0, unit: 'mg', value: 2.0 }",
            vec!["value"],
        ),
        (
            "using FHIR\ndefine X: FHIR.Patient { id: 'a', \"id\": 'b' }",
            vec!["\"id\""],
        ),
    ] {
        let expected: Vec<_> = at.iter().map(|&at| (Code::DuplicateName, at)).collect();
        let compilation = rejects(body, &expected);
        let text = format!("library Test\n{body}");
        let first = &compilation.diagnostics[0].labels[0];
        let name = at[0].trim_matches('"');
        assert_eq!(&text[first.span.range()], name);
        assert!(first.span.range().start < compilation.diagnostics[0].span.range().start);
    }
    // Every other instance is as before, nested ones of the same names included.
    elm("define type T { a Integer, t T }\ndefine X: T { a: 1, t: T { a: 2 } }");

    // 1.5 keeps both, as the Reference Translator does.
    let one = "library Test\ndefine X: System.Quantity { value: 1.0, unit: 'mg', value: 2.0 }";
    let elm = json_of(&run(LanguageVersion::V1_5, one));
    let elements = &statement(&elm, "X")["expression"]["element"];
    let names: Vec<_> = elements
        .as_array()
        .expect("elements")
        .iter()
        .map(|element| &element["name"])
        .collect();
    assert_eq!(names, ["value", "unit", "value"]);
}

#[test]
fn a_prohibited_element_cannot_be_used() {
    let declared = "define type T extends Base { b String }\n\
                    define type Base { /* @prohibited: true */ a Integer,\n\
                    // @prohibited: false\n\
                    c Integer }\n";
    let elm = elm(&format!(
        "{declared}define X: T {{ b: 'x' }}\ndefine C: X.children()\ndefine D: X.c"
    ));
    let elements = &named(&elm, "infoDefs", "Base")["element"];
    assert_eq!(elements[0]["prohibited"], true);
    assert_eq!(elements[1].get("prohibited"), None);
    assert_eq!(
        elements[0]["annotation"][0]["t"],
        json!([{ "name": "prohibited", "value": "true" }])
    );
    // It is no child either.
    let children = &statement(&elm, "C")["resultTypeSpecifier"]["elementType"]["choice"];
    assert_eq!(
        semantic(children),
        json!([
            named_type(&system("Integer")),
            named_type(&system("String"))
        ])
    );
    let children_without_c = "define type T { /* @prohibited */ a Integer, b String }\n\
                              define X: T { b: 'x' }.children()";
    let elm = self::elm(children_without_c);
    let child = &statement(&elm, "X")["resultTypeSpecifier"]["elementType"];
    assert_eq!(semantic(child), named_type(&system("String")));

    for body in [
        "define X: T { b: 'x' }.a",
        "define X: T { a: 1 }",
        "define X: { T { b: 'x' } }.a",
    ] {
        let body = format!("{declared}{body}");
        let compilation = rejects(&body, &[(Code::ProhibitedElement, "a")]);
        let at = declared.find("a Integer").expect("in the source");
        assert_eq!(places(&body, &compilation).1, [at]);
    }
    // A derived type has it, so it cannot be declared again.
    rejects(
        "define type T extends Base { a String }\ndefine type Base { /* @prohibited */ a String }",
        &[(Code::ElementRedeclared, "a")],
    );
}

#[test]
fn a_prohibited_element_is_shown_where_the_library_has_it_now() {
    let shared = "library Shared\ndefine type T { /* @prohibited */ a Integer, b Integer }\n\
                  define H: T { b: 1 }";
    let own = format!("{shared}\ndefine X: H.a");
    let moved = own.replace("library Shared\n", "library Shared\n\n// Moved.\n");
    let cache = Cache::new(options(LanguageVersion::V2_0));
    let sources = Sources(vec![("Shared", shared)]);
    for text in [&moved, &own, &moved] {
        let compilation = compile(&Source::new("Shared.cql", text.as_str()), &sources, &cache);
        let label = &compilation.diagnostics[0].labels[0].span;
        let at = text.find("a Integer").expect("in the source");
        assert_eq!(label.range(), at..at + 1);
    }
    // An includer does not know where it is.
    let root = "library Root\ninclude Shared\ndefine X: Shared.H.a";
    let compilation = compile(&Source::new("Root.cql", root), &sources, &cache);
    assert_eq!(
        found(root, &compilation),
        [(Code::ProhibitedElement, Severity::Error, "a")]
    );
    assert_eq!(compilation.diagnostics[0].labels, []);
}

#[test]
fn element_tags_that_change_its_meaning_are_never_ignored() {
    for tag in [
        "@oneBased",
        "@oneBased: true",
        "@target: value",
        "@min: 1",
        "@max: 0",
        "@binding: http://example.org/vs",
    ] {
        let name = tag.split(':').next().unwrap_or(tag);
        rejects(
            &format!("define type T {{ a String, /* {tag} */ b List<String> }}"),
            &[(Code::Unsupported, name)],
        );
    }
    for tags in ["@prohibited: maybe", "@note @prohibited: 1"] {
        rejects(
            &format!("define type T {{ /* {tags} */ a String }}"),
            &[(Code::TypeMetadataInvalid, "@prohibited")],
        );
    }
    let twice = "define type T { /* @prohibited: true */ // @prohibited: false\n a String }";
    let compilation = rejects(twice, &[(Code::TypeMetadataInvalid, "@prohibited")]);
    let first = twice.find("@prohibited").expect("in the source");
    assert_eq!(places(twice, &compilation).1, [first]);
    rejects(
        "define type T { a String, b String // @note @prohibited: true\n}",
        &[(Code::TypeMetadataInvalid, "@prohibited")],
    );
    rejects(
        "define type T { /* @constraint: error */ a String }",
        &[(Code::ConstraintInvalid, "@constraint")],
    );

    // The rest are ordinary tags, and so is what is not in a comment before the element.
    let elm = elm("define type T {\n\
         /* @description: The \"a\" @mustSupport: true @author: A */\n a String,\n\
         // @oneBased: false\n b List<String>\n}\n\
         define X: T { a: 'x' }.a\n\
         /* @prohibited @oneBased */\ndefine Y: 1");
    let elements = &named(&elm, "infoDefs", "T")["element"];
    assert_eq!(
        elements[0]["annotation"][0]["t"],
        json!([
            { "name": "description", "value": "The \"a\"" },
            { "name": "mustSupport", "value": "true" },
            { "name": "author", "value": "A" },
        ])
    );
    assert_eq!(elements[1].get("oneBased"), None);
}
