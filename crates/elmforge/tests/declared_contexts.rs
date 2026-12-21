//! Contexts, context relationships, and retrievable class types that a Library declares, through
//! the public compile seam (#140).
//!
//! - `define context` makes a `ContextInfoDef` with the name, the class type, and the key elements
//!   (spec: 03-developersguide#defining-contexts, 04-logicalspecification#contextinfodef). A type's
//!   `related to` clauses are its `contextRelationship`s
//!   (04-logicalspecification#relationshipinfodef).
//! - `retrievable`, `primary code path`, and the tags of those names, are what the attributes of a
//!   Model Info's class are (03-developersguide#defining-class-types,
//!   04-logicalspecification#classinfodef). So a Retrieve of a declared class is the Retrieve of a
//!   Model Info's class: its `dataType`, `templateId`, `codeProperty`, `codeComparator`, `codes`,
//!   and `context` (04-logicalspecification#retrieve).
//! - An included Library with contexts is a model in use (03-developersguide#multiple-data-models),
//!   directly and not through another (03-developersguide#defining-contexts).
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
  <typeInfo xsi:type="ClassInfo" name="id" baseType="System.Any">
    <element name="value" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="date" baseType="System.Any">
    <element name="value" elementType="System.Date"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Reference" baseType="System.Any">
    <element name="reference" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Patient" baseType="System.Any" retrievable="true"
      identifier="http://hl7.org/fhir/StructureDefinition/Patient">
    <element name="id" elementType="FHIR.id"/>
    <element name="birthDate" elementType="FHIR.date"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Practitioner" baseType="System.Any" retrievable="true">
    <element name="id" elementType="FHIR.id"/></typeInfo>
  <contextInfo name="Patient" keyElement="id" birthDateElement="birthDate.value">
    <contextType namespace="FHIR" name="Patient"/></contextInfo>
  <contextInfo name="Practitioner" keyElement="id">
    <contextType namespace="FHIR" name="Practitioner"/></contextInfo>
</modelInfo>"#;

/// A model whose types have more than one date that could be the birth date.
const BIRTH_DATES: &str = r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" name="M" url="http://example.org/m">
  <typeInfo xsi:type="ClassInfo" name="Person" baseType="System.Any" retrievable="true">
    <element name="id" elementType="System.String"/>
    <element name="born" elementType="System.Date"/>
    <element name="other" elementType="System.Date"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Twice" baseType="System.Any" retrievable="true">
    <element name="id" elementType="System.String"/>
    <element name="first" elementType="System.Date"/>
    <element name="second" elementType="System.Date"/></typeInfo>
  <contextInfo name="Patient" keyElement="id" birthDateElement="born">
    <contextType namespace="M" name="Person"/></contextInfo>
  <contextInfo name="B" keyElement="id" birthDateElement="second">
    <contextType namespace="M" name="Twice"/></contextInfo>
  <contextInfo name="A" keyElement="id" birthDateElement="first">
    <contextType namespace="M" name="Twice"/></contextInfo>
</modelInfo>"#;

/// A model as a Library, and the same one as a Model Info. The Model Info's URL is the Library's
/// name, so that both have the same type names in ELM.
const CLINIC: &str = "\
library Clinic
define type Visit {
  subject Person,
  code Code,
  reasons List<Concept>,
  kind String,
  used ValueSet
} label \"A Visit\" identifier 'http://example.org/Visit' retrievable
  primary code path code
  related to Person by { subject }
define context Person of type Person with key { id }
define type Person { id String, name String } identifier 'http://example.org/Person' retrievable
define type Note { subject Person, topic List<Concept>, visit Visit }
  retrievable primary code path topic related to Person by { subject.id }
";

const CLINIC_XML: &str = r#"<modelInfo xmlns="urn:hl7-org:elm-modelinfo:r1"
    xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" name="Clinic" url="Clinic">
  <typeInfo xsi:type="ClassInfo" name="Visit" baseType="System.Any" label="A Visit"
      identifier="http://example.org/Visit" retrievable="true" primaryCodePath="code">
    <element name="subject" elementType="Clinic.Person"/>
    <element name="code" elementType="System.Code"/>
    <element name="reasons" elementType="list&lt;System.Concept&gt;"/>
    <element name="kind" elementType="System.String"/>
    <element name="used" elementType="System.ValueSet"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Person" baseType="System.Any" retrievable="true"
      identifier="http://example.org/Person">
    <element name="id" elementType="System.String"/>
    <element name="name" elementType="System.String"/></typeInfo>
  <typeInfo xsi:type="ClassInfo" name="Note" baseType="System.Any" retrievable="true"
      primaryCodePath="topic">
    <element name="subject" elementType="Clinic.Person"/>
    <element name="topic" elementType="list&lt;System.Concept&gt;"/>
    <element name="visit" elementType="Clinic.Visit"/></typeInfo>
  <contextInfo name="Person" keyElement="id">
    <contextType namespace="Clinic" name="Person"/></contextInfo>
</modelInfo>"#;

const TERMS: &str = "
codesystem \"CS\": 'http://example.org/cs'
valueset \"VS\": 'http://example.org/vs'
code \"C\": 'c' from \"CS\"
concept \"K\": { \"C\" }
";

/// Every form of Retrieve, over the model `Clinic`.
const RETRIEVES: &str = "
context Unfiltered
define One: First([Person])
define Related: [One -> Visit: \"VS\"]
define All: [Visit]
context Clinic.Person
define Name: Person.name
define Everything: [Visit]
define Labelled: [\"A Visit\"]
define InValueSet: [Visit: \"VS\"]
define InCodeSystem: [Visit: \"CS\"]
define ByCode: [Visit: \"C\"]
define ByConcept: [Clinic.Visit: \"K\"]
define ByCodes: [Visit: { \"C\", \"C\" }]
define ByPath: [Visit: reasons in \"VS\"]
define ByComparator: [Visit: code ~ \"C\"]
define ByEquivalentIn: [Visit: code ~in \"VS\"]
define ByEquivalentContains: [Visit: reasons ~contains \"C\"]
define ByVocabulary: [Visit: used ~contains \"C\"]
define ByList: [Note: \"VS\"]
define Joined: [Visit: \"VS\"] V with [Note] N such that N.visit = V return V.kind
";

/// The Library `Clinic` with the Retrieves in it.
fn own_retrieves() -> String {
    CLINIC.replacen("Clinic\n", &format!("Clinic\n{TERMS}"), 1) + RETRIEVES
}

struct Host<'a>(&'a [(&'a str, &'a str)]);

impl Resolver for Host<'_> {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        match request.name {
            "FHIR" => Some(Source::new("FHIR.xml", FHIR)),
            "M" => Some(Source::new("M.xml", BIRTH_DATES)),
            "Clinic" => Some(Source::new("Clinic.xml", CLINIC_XML)),
            _ => None,
        }
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let name = request.version.map_or_else(
            || request.name.to_owned(),
            |version| format!("{}-{version}", request.name),
        );
        let (name, text) = self.0.iter().find(|(library, _)| *library == name)?;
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

#[track_caller]
fn elm(text: &str) -> Value {
    json_of(&run(&[], text))
}

fn found<'a>(text: &'a str, diagnostics: &[Diagnostic]) -> Vec<(Code, &'a str)> {
    diagnostics
        .iter()
        .map(|d| {
            assert_eq!(d.severity, Severity::Error);
            assert_eq!(d.span.source.to_string(), "Root.cql", "{d:?}");
            (d.code, &text[d.span.range()])
        })
        .collect()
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

fn info_defs(elm: &Value) -> Value {
    semantic(&elm["library"]["infoDefs"]["def"])
}

fn info<'a>(elm: &'a Value, kind: &str, name: &str) -> &'a Value {
    let defs = elm["library"]["infoDefs"]["def"].as_array();
    defs.and_then(|defs| {
        defs.iter()
            .find(|def| def["name"] == name && def["type"] == kind)
    })
    .expect("a definition of that name")
}

fn expression(elm: &Value, name: &str) -> Value {
    let defs = elm["library"]["statements"]["def"].as_array();
    let def = defs.and_then(|defs| defs.iter().find(|def| def["name"] == name));
    semantic(&def.expect("a statement of that name")["expression"])
}

fn system(name: &str) -> String {
    format!("{{urn:hl7-org:elm-types:r1}}{name}")
}

#[test]
fn elm_has_the_context_the_relationship_and_the_retrieve_metadata() {
    let mut bare = options(LanguageVersion::V2_0);
    bare.result_types = false;
    bare.locators = false;
    bare.local_ids = false;
    bare.signatures = false;
    bare.narrative = false;
    let text = "library Test\n\
                define type Visit { subject Person, code Code } label Seen identifier 'v' \
                retrievable primary code path code related to Person by { code.code, subject.id }\n\
                define context Person of type Test.Person with key { id, name.family }\n\
                define type Person { id String, name Tuple { family String } }";
    let elm = json_of(&run_on(&Cache::new(bare), &[], text));
    let named =
        |name: &str| json!({ "type": "NamedTypeSpecifier", "name": name, "annotation": [] });
    let element = |name: &str, ty: Value| json!({ "name": name, "annotation": [], "elementTypeSpecifier": ty });
    assert_eq!(
        elm["library"]["infoDefs"]["def"],
        json!([
            {
                "type": "ClassInfoDef",
                "namespace": "Test",
                "name": "Visit",
                "identifier": "v",
                "label": "Seen",
                "retrievable": true,
                "primaryCodePath": "code",
                "annotation": [],
                "baseTypeSpecifier": named(&system("Any")),
                "element": [
                    element("subject", named("{Test}Person")),
                    element("code", named(&system("Code"))),
                ],
                "contextRelationship": [{
                    "context": "Person", "relatedKeyElement": ["code.code", "subject.id"], "annotation": [],
                }],
                "targetContextRelationship": [],
            },
            {
                "type": "ContextInfoDef",
                "name": "Person",
                "annotation": [],
                "contextType": { "name": "{Test}Person", "annotation": [] },
                "keyElement": ["id", "name.family"],
            },
            {
                "type": "ClassInfoDef",
                "namespace": "Test",
                "name": "Person",
                "annotation": [],
                "baseTypeSpecifier": named(&system("Any")),
                "element": [
                    element("id", named(&system("String"))),
                    element("name", json!({
                        "type": "TupleTypeSpecifier",
                        "annotation": [],
                        "element": [{
                            "name": "family",
                            "annotation": [],
                            "elementType": named(&system("String")),
                        }],
                    })),
                ],
                "contextRelationship": [],
                "targetContextRelationship": [],
            },
        ])
    );
    // The other options only add metadata.
    assert_eq!(info_defs(&elm), info_defs(&json_of(&run(&[], text))));
}

#[test]
fn a_key_and_a_relationship_have_an_element_for_each_part_in_order() {
    let elm = elm("library Test\n\
         define type Visit { by Integer, for Tuple { site String, number Integer } }\n  \
         related to Person by { for.site, for.number }\n  related to Staff by { by }\n\
         define context Person of type Person with key { id.site, id.number }\n\
         define type Person { id Tuple { site String, number Integer } }\n\
         define type Worker { number Integer }\n\
         define context Staff of type Worker with key { number }");
    assert_eq!(
        info(&elm, "ContextInfoDef", "Person")["keyElement"],
        json!(["id.site", "id.number"])
    );
    // The name of a context is not that of its type.
    assert_eq!(
        semantic(info(&elm, "ContextInfoDef", "Staff")),
        json!({
            "type": "ContextInfoDef",
            "name": "Staff",
            "contextType": { "name": "{Test}Worker" },
            "keyElement": ["number"],
        })
    );
    assert_eq!(
        semantic(&info(&elm, "ClassInfoDef", "Visit")["contextRelationship"]),
        json!([
            { "context": "Person", "relatedKeyElement": ["for.site", "for.number"] },
            { "context": "Staff", "relatedKeyElement": ["by"] },
        ])
    );
}

#[test]
fn metadata_may_be_given_by_tags() {
    let clauses = "library Test\nvalueset VS: 'vs'\n\
                   define type Visit { codes List<Code> } retrievable primary code path codes\n\
                   define X: [Visit: VS]";
    for tags in [
        "@retrievable: true\n@primaryCodePath: codes",
        "@primaryCodePath: \"codes\"\n@retrievable",
    ] {
        let text = clauses
            .replace("define type", &format!("/*\n{tags}\n*/\ndefine type"))
            .replace(" retrievable primary code path codes", "");
        let (tagged, plain) = (elm(&text), elm(clauses));
        assert_eq!(info_defs(&tagged), info_defs(&plain), "{tags}");
        assert_eq!(expression(&tagged, "X"), expression(&plain, "X"));
    }
    let off = "library Test\n/* @retrievable: false */\ndefine type T { a Code }";
    assert_eq!(
        info(&elm(off), "ClassInfoDef", "T").get("retrievable"),
        None
    );
    let invalid = Code::TypeMetadataInvalid;
    for (tag, clause, at) in [
        ("@retrievable: maybe", "", "@retrievable"),
        ("@retrievable: true", "retrievable", "@retrievable"),
        ("@primaryCodePath", "", "@primaryCodePath"),
        ("@primaryCodePath: a..b", "", "@primaryCodePath"),
        (
            "@primaryCodePath: a",
            "primary code path a",
            "@primaryCodePath",
        ),
    ] {
        rejects(
            &format!("library Test\n/* {tag}\n*/\ndefine type T {{ a Code }} {clause}"),
            &[(invalid, at)],
        );
    }
    rejects(
        "library Test\n// @primaryValueSetPath: a\ndefine type T { a Code }",
        &[(Code::Unsupported, "@primaryValueSetPath")],
    );
}

/// The statements and contexts are those of the same model as a Model Info.
#[test]
fn an_included_model_compiles_as_the_same_model_info_does() {
    let library = |model: &str| format!("library Root\n{model} Clinic\n{TERMS}{RETRIEVES}");
    let external = elm(&library("using"));
    let included = json_of(&run(&[("Clinic", CLINIC)], &library("include")));
    for section in ["contexts", "statements"] {
        assert_eq!(
            semantic(&included["library"][section]),
            semantic(&external["library"][section])
        );
    }
    // So are those in the Library that declares it.
    let own = elm(&own_retrieves());
    assert_eq!(
        semantic(&own["library"]["statements"]),
        semantic(&external["library"]["statements"])
    );
    assert_eq!(included["library"].get("infoDefs"), None);
}

#[test]
fn a_retrieve_of_a_declared_class_has_its_type_code_path_and_context() {
    let elm = elm(&own_retrieves());
    // The context is in the statement, and the Retrieve has none of its own.
    assert_eq!(
        semantic(&elm["library"]["contexts"]["def"]),
        json!([{ "name": "Unfiltered" }, { "name": "Clinic.Person" }])
    );
    // spec: 03-developersguide#patient-context: the implicit definition of the subject.
    let subject = json!({
        "type": "SingletonFrom",
        "operand": {
            "type": "Retrieve",
            "dataType": "{Clinic}Person",
            "templateId": "http://example.org/Person",
        },
    });
    assert_eq!(expression(&elm, "Person"), subject);
    let defs = elm["library"]["statements"]["def"].as_array();
    for name in ["Person", "Everything", "InValueSet"] {
        let def = defs.and_then(|defs| defs.iter().find(|def| def["name"] == name));
        assert_eq!(def.expect("a statement")["context"], "Clinic.Person");
    }
    let code = json!({ "type": "ToList", "operand": { "type": "CodeRef", "name": "C" } });
    let value_set = json!({ "type": "ValueSetRef", "name": "VS", "preserve": true });
    for (name, path, comparator, codes) in [
        ("InValueSet", "code", "in", &value_set),
        ("ByCode", "code", "~", &code),
        ("ByComparator", "code", "~", &code),
        ("ByPath", "reasons", "in", &value_set),
        ("ByEquivalentIn", "code", "~in", &value_set),
        ("ByEquivalentContains", "reasons", "~contains", &code),
        ("ByVocabulary", "used", "~contains", &code),
    ] {
        let expected = json!({
            "type": "Retrieve",
            "dataType": "{Clinic}Visit",
            "templateId": "http://example.org/Visit",
            "codeProperty": path,
            "codeComparator": comparator,
            "codes": codes,
        });
        assert_eq!(expression(&elm, name), expected, "{name}");
    }
    // One with no `identifier` has no `templateId`.
    let list = expression(&elm, "ByList");
    assert_eq!(list["dataType"], "{Clinic}Note");
    assert_eq!(list["codeProperty"], "topic");
    assert_eq!(list.get("templateId"), None);
    assert_eq!(
        expression(&elm, "Related")["context"],
        json!({ "type": "ExpressionRef", "name": "One" })
    );
}

#[test]
fn a_context_may_be_of_an_external_type() {
    let terms = "codesystem CS: 'cs'\ncode \"C\": 'c' from CS\n";
    let head = "library Clinic\nusing FHIR\n";
    let model = "define context Patient of type FHIR.Patient with key { id }\n\
                 define context Subject of type FHIR.Practitioner with key { id.value }\n\
                 define type Visit { patient FHIR.Reference, who String, code Code }\n  \
                 retrievable primary code path code\n  related to Patient by { patient }\n  \
                 related to Subject by { who }\n";
    let body = "context Patient\ndefine Visits: [Visit: \"C\"]\ndefine Age: AgeInYears()\n\
                context Subject\ndefine Mine: [Visit]\ndefine Id: Subject.id\n";
    let own = elm(&format!("{head}{terms}{model}{body}"));
    let model = &format!("{head}{model}");
    // The same type as FHIR's own context is the same context, whichever of them is named.
    let consumer = |using: &str| {
        let text = format!("library Root\n{using}\ninclude Clinic called M\n{terms}{body}");
        json_of(&run(&[("Clinic", model)], &text))
    };
    let using = consumer("using FHIR");
    for elm in [&own, &consumer(""), &using] {
        assert_eq!(
            expression(elm, "Patient")["operand"],
            json!({
                "type": "Retrieve",
                "dataType": "{http://hl7.org/fhir}Patient",
                "templateId": "http://hl7.org/fhir/StructureDefinition/Patient",
            })
        );
        assert_eq!(
            expression(elm, "Subject")["operand"]["dataType"],
            "{http://hl7.org/fhir}Practitioner"
        );
        assert_eq!(expression(elm, "Visits")["dataType"], "{Clinic}Visit");
        assert_eq!(expression(elm, "Visits")["codeProperty"], "code");
    }
    assert_eq!(
        semantic(info(&own, "ContextInfoDef", "Patient")),
        json!({
            "type": "ContextInfoDef",
            "name": "Patient",
            "contextType": { "name": "{http://hl7.org/fhir}Patient" },
            "keyElement": ["id"],
        })
    );
    // FHIR's own context says where the birth date is.
    let age = expression(&using, "Age");
    assert_eq!(age["type"], "CalculateAge");
    for elm in [&own, &consumer("")] {
        assert_eq!(expression(elm, "Age"), age);
    }
}

#[test]
fn a_consumer_names_a_context_as_it_does_a_type() {
    let libraries = [("Clinic", CLINIC)];
    let subject = |text: &str| {
        let elm = json_of(&run(&libraries, text));
        expression(&elm, "Person")["operand"]["dataType"].clone()
    };
    for text in [
        "library Root include Clinic context Person define X: Person.id",
        "library Root include Clinic context Clinic.Person define X: Person.id",
        "library Root include Clinic called C context C.Person define X: Person.id",
        "library Root include Clinic called C context Person define X: C.Visit { code: null }",
        // One Library by two names is one model.
        "library Root include Clinic called A include Clinic called B context Person define X: 1",
        // The type relates to the context of the included Library.
        "library Root include Clinic called C\n\
         define type Bill { whom C.Person } retrievable related to C.Person by { whom }\n\
         context Person define X: [Bill]",
    ] {
        assert_eq!(subject(text), "{Clinic}Person", "{text}");
    }
    let unresolved = Code::UnresolvedName;
    for (context, at) in [
        ("Clinic.Person", "Clinic"),
        ("C.Persons", "Persons"),
        ("Persons", "Persons"),
        ("Root.Person", "Root"),
        ("C.Visit", "Visit"),
    ] {
        let text = format!("library Root include Clinic called C context {context} define X: 1");
        rejects_with(&libraries, &text, &[(unresolved, at)]);
    }
    // Only a direct `include` makes them available.
    let through = [
        ("Clinic", CLINIC),
        ("Between", "library Between include Clinic define X: 1"),
    ];
    rejects_with(
        &through,
        "library Root include Between context Person define X: Between.X",
        &[(unresolved, "Person")],
    );
    // The name of the own Library is a model's only when it declares one.
    elm(
        "library Clinic define type Person { id String } retrievable\n\
         define context Person of type Person with key { id }\n\
         context Clinic.Person define X: Person.id",
    );
}

#[test]
fn a_related_context_needs_a_direct_include() {
    let base = "library Base define type Person { id String } retrievable\n\
                define context Person of type Person with key { id }";
    let mid = "library Mid include Base called B\n\
               define type Friend extends B.Person { since Date } retrievable\n\
               define type Box { person B.Person }\n\
               context Unfiltered define P: First([B.Person]) define F: First([Friend])\n\
               define C: if true then P else 1 as Choice<Integer, B.Person>\n\
               define E: P as Choice<B.Person, List<Integer>>\n\
               define Patient: First([FHIR.Patient])";
    let mid = mid.replacen("Mid ", "Mid using FHIR ", 1);
    let libraries = [("Base", base), ("Mid", mid.as_str())];
    let visit = "define type Visit { who String } retrievable";
    let text = |include: &str, value: &str| {
        format!(
            "library Main {include} include Mid called M {visit}\n\
             context Unfiltered define X: [{value} -> Visit]"
        )
    };
    // The value's own type, that of a base type, and one alternative of a choice.
    for value in ["M.P", "M.F", "M.E"] {
        let compilation = rejects_with(
            &libraries,
            &text("", value),
            &[(Code::InvalidRelatedContext, value)],
        );
        assert_eq!(
            compilation.diagnostics[0].notes,
            ["the Library `Base` declares one, and must be included directly to use it"]
        );
        json_of(&run(&libraries, &text("include Base", value)));
    }
    // The context of a Model Info's type goes with the type, and a primitive value may be a key.
    for value in ["M.Patient", "M.C"] {
        json_of(&run(&libraries, &text("", value)));
    }
    // A relationship element is the subject of another context only when that is in use.
    let related = |include: &str| {
        format!(
            "library Main {include} include Mid called M\n\
             define type Me {{ id String }} define context Me of type Me with key {{ id }}\n\
             define type Visit {{ box M.Box }} related to Me by {{ box.person }}"
        )
    };
    json_of(&run(&libraries, &related("")));
    rejects_with(
        &libraries,
        &related("include Base"),
        &[(Code::TypeMismatch, "box.person")],
    );
}

#[test]
fn a_related_context_whose_declaration_failed_is_reported_once() {
    let model = "define type Person { id String } retrievable\n\
                 define context Person of type Nothing with key { id }\n\
                 define type Visit { who String } retrievable\n";
    let unresolved = &[(Code::UnresolvedName, "Nothing")];
    let own = "context Unfiltered define P: First([Person]) define X: [P -> Visit]";
    rejects(&format!("library Clinic {model}{own}"), unresolved);
    // Including the Library, only its own error is reported.
    let clinic = format!("library Clinic {model}");
    let text = format!("library Main include Clinic {own}");
    let compilation = run(&[("Clinic", &clinic)], &text);
    let [diagnostic] = &compilation.diagnostics[..] else {
        unreachable!("{:#?}", compilation.diagnostics)
    };
    assert_eq!(diagnostic.code, Code::UnresolvedName);
    assert_eq!(diagnostic.span.source.to_string(), "Clinic.cql");
    // A list is no context, whatever failed.
    let list = "context Unfiltered define P: [Person] define X: [P -> Visit]";
    rejects(
        &format!("library Clinic {model}{list}"),
        &[unresolved[0], (Code::InvalidRelatedContext, "P")],
    );
}

#[test]
fn a_context_name_is_ambiguous_only_between_types() {
    let mine = "library Mine define type Patient { id String } retrievable\n\
                define context Patient of type Patient with key { id }";
    let libraries = [("Mine", mine)];
    let compilation = rejects_with(
        &libraries,
        "library Root using FHIR include Mine called M context Patient define X: 1",
        &[(Code::AmbiguousTypeName, "Patient")],
    );
    assert_eq!(
        compilation.diagnostics[0].notes,
        ["it may be `M.Patient`", "it may be `FHIR.Patient`"]
    );
    for (model, ty) in [
        ("M", "{Mine}Patient"),
        ("FHIR", "{http://hl7.org/fhir}Patient"),
    ] {
        let text = format!(
            "library Root using FHIR include Mine called M context {model}.Patient define X: 1"
        );
        let elm = json_of(&run(&libraries, &text));
        assert_eq!(expression(&elm, "Patient")["operand"]["dataType"], ty);
    }
}

#[test]
fn duplicate_contexts_are_reported() {
    let person = "define type Person { id String, no Integer }\n\
                  define type Other { id String }\n";
    let first = "define context Person of type Person with key { id }\n";
    let compilation = rejects(
        &format!(
            "library Test {person}{first}define context Person of type Other with key {{ id }}\n\
             context Person define X: Person.no"
        ),
        &[(Code::DuplicateName, "Person")],
    );
    let labels = &compilation.diagnostics[0].labels;
    assert_eq!(labels[0].message, "first declared here");
    // Another name does not make another context of one type.
    let compilation = rejects(
        &format!(
            "library Test {person}{first}define context Subject of type Test.Person with key {{ no }}"
        ),
        &[(Code::DuplicateContextType, "Test.Person")],
    );
    assert_eq!(
        compilation.diagnostics[0].code.to_string(),
        "context/duplicate-type"
    );
    // Every Library has this one.
    rejects(
        &format!("library Test {person}define context Unfiltered of type Person with key {{ id }}"),
        &[(Code::DuplicateName, "Unfiltered")],
    );
}

#[test]
fn contexts_of_one_type_from_two_libraries_are_reported() {
    let context = |library: &str, name: &str| {
        format!(
            "library {library} using FHIR\n\
             define context {name} of type FHIR.Patient with key {{ id }}"
        )
    };
    let (a, b) = (context("A", "Patient"), context("B", "Subject"));
    let both = "library Both include A include B define X: 1";
    let libraries = [("A", a.as_str()), ("B", b.as_str()), ("Both", both)];
    let code = Code::DuplicateContextType;
    // spec: "an error on the include statement is raised".
    for (text, at) in [
        ("library Root include A include B define X: 1", "include B"),
        (
            "library Root include B include A context Patient define X: 1",
            "include A",
        ),
    ] {
        let compilation = rejects_with(&libraries, text, &[(code, at)]);
        assert_eq!(compilation.diagnostics[0].labels.len(), 1);
    }
    let text = "library Root using FHIR include A\n\
                define context P of type FHIR.Patient with key { id }";
    rejects_with(&libraries, text, &[(code, "FHIR.Patient")]);
    // A context that another Library includes is not in use here.
    let text = "library Root include A include C context Patient define X: C.X";
    let c = "library C include B define X: 1";
    json_of(&run(&[("A", &a), ("B", &b), ("C", c)], text));
}

#[test]
fn a_context_needs_a_class_type_and_its_elements() {
    let person = "define type Person { id String, // @prohibited\n no Integer }\n";
    let context = |ty: &str, keys: &str| {
        format!("library Test {person}define context P of type {ty} with key {{ {keys} }}")
    };
    for (ty, keys, expected) in [
        ("Missing", "id", &[(Code::UnresolvedName, "Missing")][..]),
        ("FHIR.Patient", "id", &[(Code::UnresolvedName, "FHIR")]),
        ("String", "id", &[(Code::TypeMismatch, "String")]),
        ("Any", "id", &[(Code::TypeMismatch, "Any")]),
        ("Person", "name", &[(Code::UnknownElement, "name")]),
        ("Person", "id.value", &[(Code::UnknownElement, "value")]),
        ("Person", "no", &[(Code::ProhibitedElement, "no")]),
        ("Person", "id, id", &[(Code::DuplicateName, "id")]),
        (
            "Person",
            "id, x, y",
            &[(Code::UnknownElement, "x"), (Code::UnknownElement, "y")],
        ),
    ] {
        // References to the context say nothing more, whatever is wrong with it.
        for rest in [
            "",
            "\ncontext P define Q: P define R: [Person] context Test.P define S: 1",
        ] {
            let text = context(ty, keys) + rest;
            let compilation = run(&[], &text);
            let diagnostics: Vec<Diagnostic> = compilation
                .diagnostics
                .iter()
                .filter(|d| d.code != Code::NotRetrievable)
                .cloned()
                .collect();
            assert_eq!(found(&text, &diagnostics), expected, "{text}");
        }
    }
}

#[test]
fn a_relationship_must_match_the_key_of_a_context() {
    let types = "using FHIR\ndefine type Person { id String, no Integer }\n\
                 define type Place { id String }\ndefine type Base { by String }\n\
                 define context Person of type Person with key { id }\n\
                 define context Place of type Place with key { id }\n\
                 define context Both of type Base with key { by, by.x }\n"
        .replace("{ by, by.x }", "{ by }");
    let related = |clause: &str| {
        format!(
            "library Test {types}define type T extends Base {{ who String, no Integer, at Place,\n\
             people List<Person>, either Choice<Integer, String>, ref FHIR.Reference }}\n{clause}"
        )
    };
    // By the value of the key, inherited or not, by the subject, or by a class that refers to it.
    for element in ["who", "by", "at.id", "people", "either", "ref", "people.id"] {
        let text = related(&format!("related to Person by {{ {element} }}"));
        let elm = json_of(&run(&[], &text));
        assert_eq!(
            semantic(&info(&elm, "ClassInfoDef", "T")["contextRelationship"]),
            json!([{ "context": "Person", "relatedKeyElement": [element] }])
        );
    }
    let mismatch = Code::TypeMismatch;
    let invalid = Code::RelationshipInvalid;
    for (clause, expected) in [
        (
            "related to Patients by { who }",
            &[(Code::UnresolvedName, "Patients")][..],
        ),
        (
            "related to X.Person by { who }",
            &[(Code::UnresolvedName, "X")],
        ),
        (
            "related to Test.X.Person by { who }",
            &[(Code::UnresolvedName, "Test.X")],
        ),
        (
            "related to Unfiltered by { who }",
            &[(Code::UnresolvedName, "Unfiltered")],
        ),
        (
            "related to Person by { nobody }",
            &[(Code::UnknownElement, "nobody")],
        ),
        (
            "related to Person by { who.id }",
            &[(Code::UnknownElement, "id")],
        ),
        ("related to Person by { no }", &[(mismatch, "no")]),
        // The subject of another context.
        ("related to Person by { at }", &[(mismatch, "at")]),
        (
            "related to Person by { who, no }",
            &[(invalid, "related to Person by { who, no }")],
        ),
        // Each is reported.
        (
            "related to Person by { no } related to Place by { nobody }",
            &[(mismatch, "no"), (Code::UnknownElement, "nobody")],
        ),
    ] {
        rejects(&related(clause), expected);
    }
    // A Model Info's context has a key too.
    let text = related("related to FHIR.Patient by { ref }");
    let elm = json_of(&run(&[], &text));
    assert_eq!(
        info(&elm, "ClassInfoDef", "T")["contextRelationship"][0]["context"],
        "FHIR.Patient"
    );
    rejects(
        &related("related to FHIR.Patient by { ref, who }"),
        &[(invalid, "related to FHIR.Patient by { ref, who }")],
    );
}

#[test]
fn a_relationship_by_a_function_is_one_unsupported_diagnostic() {
    let text = |key: &str, by: &str| {
        format!(
            "library Test define type P {{ id String }}\n\
             define context P of type P with key {{ {key} }}\n\
             define type T {{ p P }} related to P by {{ {by} }}\ndefine X: T {{ p: null }}"
        )
    };
    let unsupported = Code::Unsupported;
    rejects(
        &text("id", "p.references()"),
        &[(unsupported, "references")],
    );
    rejects(&text("id.lower(), id", "p"), &[(unsupported, "lower")]);
}

#[test]
fn a_primary_code_path_must_lead_to_codes() {
    let text = |path: &str| {
        format!(
            "library Test codesystem CS: 'cs'\ncode C: 'c' from CS\n\
             define type T {{ code Code, at Date, many List<Quantity>, any Any,\n\
             nested Tuple {{ code Concept }}, either Choice<Integer, Code>, own Own }} retrievable\n  \
             primary code path {path}\ndefine type Own {{ code Code }}\n\
             define X: [T: C]"
        )
    };
    for path in ["code", "nested.code", "own.code", "either"] {
        let elm = json_of(&run(&[], &text(path)));
        assert_eq!(info(&elm, "ClassInfoDef", "T")["primaryCodePath"], path);
        let retrieve = expression(&elm, "X");
        // A choice is a union of the Retrieves by each alternative that has codes.
        if path != "either" {
            assert_eq!(retrieve["codeProperty"], path, "{retrieve}");
        }
    }
    // A Retrieve by the same path says nothing more.
    for (path, expected) in [
        ("missing", (Code::UnknownElement, "missing")),
        ("code.missing", (Code::UnknownElement, "missing")),
        ("at", (Code::TypeMismatch, "at")),
        ("many", (Code::TypeMismatch, "many")),
        ("nested", (Code::TypeMismatch, "nested")),
    ] {
        let source = text(path);
        let compilation = run(&[], &source);
        let diagnostics = &compilation.diagnostics;
        assert_eq!(found(&source, diagnostics), [expected], "{path}");
    }
}

#[test]
fn a_retrieve_must_name_a_retrievable_type_and_a_code_path() {
    let types = "define type Plain { code Code }\n\
                 define type Seen extends Plain { id String } retrievable\n\
                 define type Kept extends Seen { more String }\n";
    let model = format!("library Clinic {types}");
    let body = "codesystem CS: 'cs'\ncode C: 'c' from CS\n";
    for (retrieve, code, at) in [
        ("[Plain]", Code::NotRetrievable, "Plain"),
        ("[Plain: C]", Code::NotRetrievable, "Plain"),
        // The metadata of a type is its own, as in a Model Info.
        ("[Kept]", Code::NotRetrievable, "Kept"),
        ("[Seen: C]", Code::CodePathMissing, "Seen"),
        ("[Seen: id in { 1 }]", Code::TerminologyMismatch, "id"),
        ("[Seen: nothing in { C }]", Code::UnknownElement, "nothing"),
    ] {
        for (libraries, text) in [
            (
                &[][..],
                format!("library Test {body}{types}define X: {retrieve}"),
            ),
            (
                &[("Clinic", model.as_str())][..],
                format!("library Root include Clinic {body}define X: {retrieve}"),
            ),
        ] {
            let compilation = run(libraries, &text);
            let diagnostics = compilation.diagnostics.iter();
            let found: Vec<_> = diagnostics
                .map(|d| (d.code, &text[d.span.range()]))
                .collect();
            assert_eq!(found, [(code, at)], "{text}");
        }
    }
    let elm = elm(&format!(
        "library Test {body}{types}define X: [Seen: code in {{ C }}]"
    ));
    assert_eq!(expression(&elm, "X")["codeProperty"], "code");
}

#[test]
fn library_tags_describe_the_model() {
    let library = |tags: &str, body: &str| {
        format!(
            "/*\n{tags}\n*/\nlibrary Test\n\
             define type Person {{ id String, born Date, home Tuple {{ since Date }} }}\n\
             define context Person of type Person with key {{ id }}\n{body}"
        )
    };
    let class = "@patientClassName: Person\n@patientBirthDatePropertyName: ";
    let age = "context Person define Age: AgeInYears()";
    for path in ["born", "home.since"] {
        let elm = elm(&library(&format!("{class}{path}"), age));
        assert_eq!(expression(&elm, "Age")["type"], "CalculateAge");
        // The same through an `include`.
        let model = library(&format!("{class}{path}"), "");
        let consumer = format!("library Root include Test {age}");
        let consumer = json_of(&run(&[("Test", &model)], &consumer));
        assert_eq!(expression(&consumer, "Age"), expression(&elm, "Age"));
    }
    // Without the tags nothing says what the birth date is.
    let without = run(&[], &library("@publisher: Me", age));
    assert_eq!(without.diagnostics.len(), 1);
    let (invalid, name, birth) = (
        Code::TypeMetadataInvalid,
        "@patientClassName",
        "@patientBirthDatePropertyName",
    );
    for (tags, expected) in [
        (
            "@patientClassName: Nobody",
            &[(Code::UnresolvedName, name)][..],
        ),
        ("@patientClassName", &[(invalid, name)]),
        ("@patientBirthDatePropertyName: born", &[(invalid, birth)]),
        (
            "@patientClassName: Person\n@patientBirthDatePropertyName: died",
            &[(Code::UnknownElement, birth)],
        ),
        (
            "@patientClassName: Person\n@patientBirthDatePropertyName: id",
            &[(Code::TypeMismatch, birth)],
        ),
        (
            "@strictRetrieveTyping: often",
            &[(invalid, "@strictRetrieveTyping")],
        ),
        (
            "@targetUrl: http://hl7.org/fhir\n@targetQualifier: m",
            &[
                (Code::Unsupported, "@targetUrl"),
                (Code::Unsupported, "@targetQualifier"),
            ],
        ),
        (
            "@defaultContext: Person",
            &[(Code::Unsupported, "@defaultContext")],
        ),
        (
            "@patientClassIdentifier: p",
            &[(Code::Unsupported, "@patientClassIdentifier")],
        ),
    ] {
        rejects(&library(tags, ""), expected);
    }
    // They are ordinary tags of a Library that is not a model.
    elm("/*\n@targetUrl: x\n@patientClassName: Nobody\n*/\nlibrary Test define X: 1");
}

/// The `Property.path` of the birth date that `AgeInYears()` takes in `context`.
#[track_caller]
fn birth_path(libraries: &[(&str, &str)], head: &str, context: &str) -> Value {
    let text = format!("{head}\ncontext {context} define Age: AgeInYears()");
    let elm = json_of(&run(libraries, &text));
    let mut at = &expression(&elm, "Age")["operand"];
    while at["type"] != "Property" {
        at = &at["operand"];
    }
    at["path"].clone()
}

#[test]
fn a_context_qualifier_chooses_the_birth_date() {
    let tags = "/*\n@patientClassName: M.Person\n@patientBirthDatePropertyName: other\n*/\n";
    let body = "library Main using M\n\
                define context Patient of type M.Person with key { id }";
    let tagged = format!("{tags}{body}");
    for (context, path) in [
        ("Main.Patient", "other"),
        ("M.Patient", "born"),
        // Both are one context, and the Library's own says first where the birth date is.
        ("Patient", "other"),
        // The declarations of one Library do not affect each other.
        (
            "M.Patient define A: AgeInYears() context Main.Patient",
            "other",
        ),
        (
            "Main.Patient define A: AgeInYears() context M.Patient",
            "born",
        ),
    ] {
        assert_eq!(birth_path(&[], &tagged, context), path, "{context}");
    }
    // Without tags, the model of the type says.
    for context in ["Main.Patient", "M.Patient", "Patient"] {
        assert_eq!(birth_path(&[], body, context), "born", "{context}");
    }
    // The same for the context of an included Library, with and without a `using` of the model.
    for (library, path) in [(tagged.as_str(), "other"), (body, "born")] {
        let libraries = [("Main", library)];
        for head in [
            "library Root include Main",
            "library Root using M include Main",
        ] {
            for context in ["Main.Patient", "Patient"] {
                assert_eq!(birth_path(&libraries, head, context), path, "{context}");
            }
        }
        let head = "library Root using M include Main";
        assert_eq!(birth_path(&libraries, head, "M.Patient"), "born");
    }
    // `M` has two contexts of `Twice`, neither of this name: the first by name says, every time.
    for _ in 0..16 {
        let head = "library Main using M define context T of type M.Twice with key { id }";
        assert_eq!(birth_path(&[], head, "T"), "first");
    }
}

#[test]
fn strict_retrieve_typing_makes_a_mismatch_an_error() {
    let text = |tag: &str| {
        format!(
            "/* {tag} */\nlibrary Test define type T {{ at Date, code Code }} retrievable\n\
             define X: [T: at in {{ 1 }}]"
        )
    };
    let severity = |tag: &str| {
        let compilation = run(&[], &text(tag));
        let [diagnostic] = compilation.diagnostics.as_slice() else {
            unreachable!("one Diagnostic: {:?}", compilation.diagnostics)
        };
        assert_eq!(diagnostic.code, Code::TerminologyMismatch);
        assert_eq!(
            compilation.elm.is_some(),
            diagnostic.severity == Severity::Warning
        );
        diagnostic.severity
    };
    assert_eq!(severity("@publisher: Me"), Severity::Warning);
    assert_eq!(severity("@strictRetrieveTyping: false"), Severity::Warning);
    assert_eq!(severity("@strictRetrieveTyping: true"), Severity::Error);
}

#[test]
fn syntax_errors_stay_in_their_declaration() {
    let types = "library Test define type Person { id String } retrievable\n";
    let rest = "\ncontext Person define X: Person.id define Y: [Person]";
    let unexpected = Code::UnexpectedToken;
    // A context that failed says nothing more where it is used.
    for (declaration, at) in [
        ("define context Person", "context"),
        ("define context Person of Person with key { id }", "Person"),
        ("define context Person of type Person", "context"),
        ("define context Person of type Person with key { }", "}"),
        ("define context Person of type Person with key { id, }", "}"),
        (
            "define context Person of type Person with key { id[0] }",
            "[",
        ),
        (
            "define context Person of type List<Person> with key { id }",
            "List",
        ),
        (
            "define context Person of type Person with key { id } retrievable",
            "retrievable",
        ),
        (
            "define private context Person of type Person with key { id }",
            "private",
        ),
        (
            "define public context Person of type Person with key { id }",
            "public",
        ),
    ] {
        rejects(&format!("{types}{declaration}{rest}"), &[(unexpected, at)]);
    }
    // One without its type does not take the next declaration with it.
    rejects(
        &format!(
            "{types}define context Other of type\ndefine context Person of type Person with key {{ id }}{rest}"
        ),
        &[(unexpected, "context")],
    );
    let person = "define context Person of type Person with key { id }\n";
    for (clause, at) in [
        ("primary path code", "path"),
        ("primary code path", "Z"),
        ("related Person by { p }", "Person"),
        ("related to Person { p }", "{"),
        ("related to Person by { }", "}"),
        ("related to Person by { p } retrievable", "retrievable"),
    ] {
        rejects(
            &format!("{types}{person}define type T {{ p Person }} {clause}\ndefine Z: [T] {rest}"),
            &[(unexpected, at)],
        );
    }
}

#[test]
fn the_new_words_are_still_names() {
    let elm = elm("library Test\n\
         define type T { retrievable String, primary Code, related String, key String, by T,\n  \
         context String, path String, code Code } retrievable\n  \
         primary code path primary related to \"key\" by { key }\n\
         define context \"key\" of type K with key { key }\ndefine type K { key String }\n\
         define X: T { key: 'a', path: 'b' }.path");
    let t = info(&elm, "ClassInfoDef", "T");
    assert_eq!(t["primaryCodePath"], "primary");
    assert_eq!(t["contextRelationship"][0]["context"], "key");
}

#[test]
fn metadata_and_narrative_cover_the_declarations() {
    let text = "library Test\n// One person.\ndefine context Person of type Person with key { id }\n\
                define type Person { id String }\n\
                define type T { p Person, c Code } retrievable primary code path c related to Person by { p }";
    let elm = elm(text);
    let r = |node: &Value| node["localId"].clone();
    let context = info(&elm, "ContextInfoDef", "Person");
    assert_eq!(context["locator"], "3:1-3:52");
    assert_eq!(context["contextType"]["locator"], "3:31-3:36");
    assert_eq!(
        context["annotation"][0]["s"],
        json!({ "value": ["// One person.\n", { "r": r(context), "value": [
            "define context Person of type ",
            { "r": r(&context["contextType"]), "value": ["Person"] },
            " with key { id }",
        ] }] })
    );
    let relationship = &info(&elm, "ClassInfoDef", "T")["contextRelationship"][0];
    let line = text.lines().last().expect("a last line");
    let start = line.find("related").expect("the clause") + 1;
    assert_eq!(
        relationship["locator"],
        format!("5:{start}-5:{}", line.len())
    );
    let narrative = info(&elm, "ClassInfoDef", "T")["annotation"][0]["s"].to_string();
    assert!(
        narrative.contains(r#""value":["related to Person by { p }"]"#),
        "{narrative}"
    );
}

#[test]
fn tags_on_a_context_stay_in_its_annotation() {
    let text = "library Test define type P { id String }\n// @author: Me\n\
                define context P of type P with key { id }";
    assert_eq!(
        info(&elm(text), "ContextInfoDef", "P")["annotation"][0]["t"],
        json!([{ "name": "author", "value": "Me" }])
    );
    rejects(
        &text.replace("@author: Me", "@constraint: error"),
        &[(Code::ConstraintInvalid, "@constraint")],
    );
}

#[test]
fn one_point_five_reports_the_version_once() {
    let one = |libraries: &[(&str, &str)], text: &str| {
        let cache = Cache::new(options(LanguageVersion::V1_5));
        run_on(&cache, libraries, text)
    };
    let required = Code::LanguageVersionRequired;
    let text = "library Test using FHIR\n\
                define context Person of type FHIR.Patient with key { id }\n\
                context Person define X: 1";
    assert_eq!(
        found(text, &one(&[], text).diagnostics),
        [(required, "context")]
    );
    // It hides nothing that 1.5 finds.
    let text = "library Test using FHIR\n\
                define context Patient of type FHIR.Patient with key { id }\n\
                context Patient define X: Patient.id + 1";
    let diagnostics = one(&[], text).diagnostics;
    assert_eq!(found(text, &diagnostics)[0], (required, "context"));
    assert_eq!(diagnostics.len(), 2);
    let text = "library Test define type T { a Code } retrievable primary code path a\n  \
                related to P by { a.b() }\ndefine X: 1";
    assert_eq!(
        found(text, &one(&[], text).diagnostics),
        [(required, "type")]
    );
    let text = "library Test define explicit conversion from A to B using C\ndefine X: 1";
    assert_eq!(
        found(text, &one(&[], text).diagnostics),
        [(required, "conversion")]
    );
    // The words are names.
    json_of(&one(
        &[],
        "library Test define retrievable: 1 define primary: 2 define related: 3\n\
         define key: retrievable + primary + related define path: key define type: path\n\
         define implicit: type define explicit: implicit define conversion: explicit",
    ));
    // The tags are ordinary ones.
    json_of(&one(
        &[],
        "/* @targetUrl: x\n @strictRetrieveTyping: often */\nlibrary Test\n\
         // @retrievable: maybe\ndefine X: 1",
    ));
}

/// What a host sees of a compile: its Diagnostics and its ELM.
fn outcome(compilation: &Compilation) -> (Vec<Diagnostic>, Option<String>) {
    (
        compilation.diagnostics.clone(),
        compilation.elm.as_ref().map(to_json),
    )
}

/// Whether the Libraries of each of `cases` compile the same on one cache, in either order, as each
/// does on its own.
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
                assert_eq!(
                    compile(&shared, index),
                    fresh[index],
                    "{first} {second} {index}"
                );
            }
        }
    }
    let shared = cache();
    let workers = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..16)
            .map(|worker| {
                let (compile, shared) = (&compile, &shared);
                scope.spawn(move || {
                    let index = worker % cases.len();
                    (index, compile(shared, index))
                })
            })
            .collect();
        let joined = workers.into_iter().map(std::thread::ScopedJoinHandle::join);
        joined.collect::<Result<Vec<_>, _>>()
    });
    for (index, outcome) in workers.expect("no panic") {
        assert_eq!(outcome, fresh[index], "{index}");
    }
}

/// The ids of types depend on what a cache has compiled before, and the order of Diagnostics does not.
#[test]
fn a_warm_cache_reports_duplicate_contexts_in_the_same_order() {
    let ty = |library: &str| format!("library {library} define type T {{ id String }}");
    let contexts = |library: &str| {
        format!(
            "library {library} include A include B\n\
             define context Second of type B.T with key {{ id }}\n\
             define context First of type A.T with key {{ id }}"
        )
    };
    let (a, b, x, y) = (ty("A"), ty("B"), contexts("X"), contexts("Y"));
    let libraries = [
        ("A", a.as_str()),
        ("B", b.as_str()),
        ("X", x.as_str()),
        ("Y", y.as_str()),
    ];
    let text = "library Root include X include Y define Z: 1";
    let code = Code::DuplicateContextType;
    let fresh = rejects_with(
        &libraries,
        text,
        &[(code, "include Y"), (code, "include Y")],
    );
    let messages: Vec<_> = fresh.diagnostics.iter().map(|d| &d.message).collect();
    assert_eq!(
        messages,
        [
            "another context is already of type A.T",
            "another context is already of type B.T"
        ]
    );
    for first in ["A include B", "B include A", "B", "Y"] {
        let shared = cache();
        let warm = format!("library Warm include {first} define Z: 1");
        json_of(&run_on(&shared, &libraries, &warm));
        assert_eq!(
            outcome(&run_on(&shared, &libraries, text)),
            outcome(&fresh),
            "{first}"
        );
    }
}

/// One Library by name and version, whose types, tags, or contexts differ, or that is in error, never
/// gets the Model of another.
#[test]
fn a_shared_cache_never_gives_another_declaration() {
    let text = |tags: &str, ty_tag: &str, clauses: &str, contexts: &str| {
        format!(
            "/*\n{tags}\n*/ library Test codesystem CS: 'cs'\ncode C: 'c' from CS\n\
             /* {ty_tag}\n*/ define type T {{ a Code, b List<Code>, d Date, e DateTime }} {clauses}\n\
             {contexts}\ndefine X: [T: C] define Y: [T: d in {{ 1 }}]\n\
             context P define Age: AgeInYears()"
        )
    };
    let retrieved = "retrievable primary code path a";
    let context = "define context P of type T with key { a }";
    let born = "@patientClassName: T\n@patientBirthDatePropertyName: ";
    let (born_d, born_e) = (format!("{born}d"), format!("{born}e"));
    let strict = format!("{born_d}\n@strictRetrieveTyping");
    let texts = [
        text(&born_d, "", retrieved, context),
        text(&born_e, "", retrieved, context),
        text(&strict, "", retrieved, context),
        text("", "", retrieved, context),
        text(&born_d, "", "retrievable primary code path b", context),
        text(&born_d, "@retrievable\n@primaryCodePath: a", "", context),
        text(&born_d, "@retrievable\n@primaryCodePath: b", "", context),
        text(&born_d, "@primaryCodePath: a", "", context),
        text(&born_d, "", retrieved, ""),
        text(
            &born_d,
            "",
            retrieved,
            "define context P of type T with key { b }",
        ),
        text(
            &born_d,
            "",
            retrieved,
            "define context Q of type T with key { a }",
        ),
        text(
            &born_d,
            "",
            retrieved,
            "define context P of type T with key { z }",
        ),
        text(
            &born_d,
            "",
            retrieved,
            "define context P of type U with key { a }",
        ),
        text(
            &born_d,
            "",
            retrieved,
            "define context P of type T with key { }",
        ),
        text(
            &born_d,
            "",
            &format!("{retrieved} related to P by {{ a }}"),
            context,
        ),
        text(
            &born_d,
            "",
            &format!("{retrieved} related to P by {{ z }}"),
            context,
        ),
    ];
    let cases: Vec<_> = texts
        .iter()
        .map(|text| (Vec::new(), text.as_str()))
        .collect();
    assert_shares(&cases);
}

/// Everything in the including Library but the version of its `include` is the same.
#[test]
fn a_shared_cache_follows_what_an_include_brings() {
    let base = |elements: &str, context: &str| {
        format!(
            "define type P {{ {elements} }} retrievable\n\
             define context {context} of type P with key {{ id }}"
        )
    };
    let bases = [
        base("id String", "P"),
        base("id Integer", "P"),
        base("id String, no Integer", "P"),
        base("id String", "Q"),
        "define type P { id String } retrievable".to_owned(),
        "define type P { id String } define context P of type P with key { }".to_owned(),
        "define type P extends Nothing { id String }".to_owned(),
    ];
    let bases = bases.iter().enumerate().map(|(version, body)| {
        let text = format!("library Base version '{version}' {body}");
        (format!("Base-{version}"), text)
    });
    let bases: Vec<(String, String)> = bases.collect();
    let libraries: Vec<_> = bases
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    // Its own context, or that of the Library it includes.
    for body in [
        "define context P of type B.P with key { id }\n",
        "",
        "define context P of type T with key { p }\n",
    ] {
        let root = |version: usize| {
            format!(
                "library Root include Base version '{version}' called B\n\
                 define type T {{ p String, b P }} retrievable related to P by {{ p }}\n\
                 {body}context P define X: P.id define Y: [T]"
            )
        };
        let roots: Vec<_> = (0..bases.len()).map(root).collect();
        let cases = roots.iter().map(|root| (libraries.clone(), root.as_str()));
        assert_shares(&cases.collect::<Vec<_>>());
    }
}
