//! Parameter constraints under CQL 2.0, through the public compile seam (#135).
//!
//! - An expression definition tagged `@constraint: error` or `@constraint: warning` must hold for
//!   its Library to be used. `@message` gives the text to report, and `@constraintScope` is
//!   `parameter` (spec: 03-developersguide#parameter-constraints).
//! - The engine evaluates a constraint, where `false` violates it and `null` satisfies it. The
//!   compiler evaluates nothing: it checks the declaration and keeps the tags in the definition's
//!   `Annotation`, with or without Source Narrative.
//!
//! The pinned translator has no 2.0 mode, and the 2.0 ELM schema has no element for a
//! constraint, so these expectations are written from the specification. Where it is silent,
//! Elmforge decides as follows:
//!
//! - "Only has access to local parameters (i.e. no data access)" is read as it is for a `bind`
//!   value (#134): the body may use this Library's parameters and System operators. A reference to
//!   an expression, a function, a terminology declaration or an included Library is out of scope
//!   whether or not it reaches data, so data access through another definition is reported at the
//!   reference that leaves the scope.
//! - The body must be Boolean, or convert to it implicitly as `null` does.
//! - `@message` and `@constraintScope` are optional. Each tag may be given once.
//! - A `@constraint` anywhere but an expression definition is an error. A `@message` or
//!   `@constraintScope` without `@constraint` is a warning and stays an ordinary tag: no consumer
//!   acts on either alone, and 1.5 Libraries may use the names.
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Severity, Source, compile, to_json,
};
use serde_json::Value;

const BOOLEAN: &str = "{urn:hl7-org:elm-types:r1}Boolean";

const PERIOD: &str = "parameter \"Measurement Period\" Interval<DateTime>\n";

/// The constraint of the publication's first example.
const YEARLY: &str = "/*\n\
                      @constraint: error\n\
                      @message: Measurement period must be in a single year\n\
                      */\n\
                      define IsYearly: start of \"Measurement Period\" same year as end of \"Measurement Period\"";

/// Serves the model `M`, with a Patient context, and the Library `Shared`.
struct Sources;

impl Resolver for Sources {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        (request.name == "M").then(|| Source::new("M.xml", MODEL))
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        (request.name == "Shared").then(|| {
            Source::new(
                "Shared.cql",
                "library Shared\n\
                 parameter Limit Integer\n\
                 define One: 1\n\
                 define function Twice(n Integer): n * 2",
            )
        })
    }
}

const MODEL: &str = "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
     xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"M\" version=\"1\" \
     url=\"urn:M\" patientClassName=\"M.Patient\" patientBirthDatePropertyName=\"birthDate\">\
     <typeInfo xsi:type=\"ClassInfo\" name=\"Patient\" baseType=\"System.Any\" retrievable=\"true\">\
     <element name=\"id\" elementType=\"System.String\"/>\
     <element name=\"birthDate\" elementType=\"System.Date\"/></typeInfo>\
     <typeInfo xsi:type=\"ClassInfo\" name=\"Encounter\" baseType=\"System.Any\" retrievable=\"true\">\
     <element name=\"id\" elementType=\"System.String\"/></typeInfo>\
     <contextInfo name=\"Patient\" keyElement=\"id\" birthDateElement=\"birthDate\">\
     <contextType namespace=\"M\" name=\"Patient\"/></contextInfo>\
     </modelInfo>";

fn options(version: LanguageVersion) -> Options {
    let mut options = Options::default();
    options.language_version = version;
    options
}

fn run_with(options: Options, body: &str) -> (String, Compilation) {
    let text = format!("library Root\n{body}");
    let cache = Cache::new(options);
    let compilation = compile(&Source::new("Root.cql", text.as_str()), &Sources, &cache);
    (text, compilation)
}

fn run(version: LanguageVersion, body: &str) -> (String, Compilation) {
    run_with(options(version), body)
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

/// The statement named `name`.
#[track_caller]
fn statement(elm: &Value, name: &str) -> Value {
    elm["library"]["statements"]["def"]
        .as_array()
        .expect("statements")
        .iter()
        .find(|def| def["name"] == name)
        .expect("a statement of that name")
        .clone()
}

/// The tags of a declaration, each with its value.
fn tags(def: &Value) -> Vec<(String, Option<String>)> {
    def["annotation"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|annotation| annotation["t"].as_array().into_iter().flatten())
        .map(|tag| {
            let name = tag["name"].as_str().expect("a tag name").to_owned();
            (name, tag["value"].as_str().map(str::to_owned))
        })
        .collect()
}

fn tag(name: &str, value: &str) -> (String, Option<String>) {
    (name.to_owned(), Some(value.to_owned()))
}

/// The statement `name` of `body`, which must compile under 2.0 with no Diagnostics.
#[track_caller]
fn accepted(body: &str, name: &str) -> Value {
    let (_, compilation) = run(LanguageVersion::V2_0, body);
    assert_eq!(compilation.diagnostics, []);
    statement(&json_of(&compilation), name)
}

/// Each Diagnostic's code, severity, and the text it points at.
fn found(text: &str, compilation: &Compilation) -> Vec<(Code, Severity, String)> {
    compilation
        .diagnostics
        .iter()
        .map(|d| {
            assert_eq!(d.span.source.as_str(), "Root.cql");
            let at = text.get(d.span.range()).unwrap_or_default();
            (d.code, d.severity, at.to_owned())
        })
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

/// A constraint over the parameter `Limit`, an Integer, with `body`, in the Patient context of
/// the model `M`; other declarations in `before` and `after`.
fn constraint_among(before: &str, body: &str, after: &str) -> String {
    format!(
        "using M version '1'\n{before}\nparameter Limit Integer\ncontext Patient\n\
         // @constraint: error\ndefine InRange: {body}\n{after}"
    )
}

fn constraint(body: &str, after: &str) -> String {
    constraint_among("", body, after)
}

#[track_caller]
fn out_of_scope(body: &str, after: &str, at: &str) {
    rejects(&constraint(body, after), Code::ConstraintOutOfScope, at);
}

#[test]
fn an_error_constraint_keeps_its_tags_and_its_expression() {
    let def = accepted(&format!("{PERIOD}{YEARLY}"), "IsYearly");
    assert_eq!(
        tags(&def),
        [
            tag("constraint", "error"),
            tag("message", "Measurement period must be in a single year"),
        ]
    );
    assert_eq!(def["resultTypeName"], BOOLEAN);
    assert_eq!(def["expression"]["type"], "SameAs");
    assert_eq!(def["expression"]["precision"], "Year");
    let period = &def["expression"]["operand"][0]["operand"];
    assert_eq!(period["type"], "ParameterRef");
    assert_eq!(period["name"], "Measurement Period");
}

#[test]
fn a_warning_constraint_with_a_scope_keeps_all_three_tags() {
    let def = accepted(
        "parameter Limit Integer\n\
         // @constraint: warning\n\
         // @message: Limit should be positive\n\
         // @constraintScope: parameter\n\
         define Positive: Limit > 0",
        "Positive",
    );
    assert_eq!(
        tags(&def),
        [
            tag("constraint", "warning"),
            tag("message", "Limit should be positive"),
            tag("constraintScope", "parameter"),
        ]
    );
}

#[test]
fn the_message_and_the_scope_are_optional() {
    let def = accepted(&constraint("Limit is not null", ""), "InRange");
    assert_eq!(tags(&def), [tag("constraint", "error")]);
    let def = accepted(
        "parameter Limit Integer\n\
         /* @constraint: error\n   @constraintScope: parameter */\n\
         define private InRange: Limit between 1 and 10",
        "InRange",
    );
    assert_eq!(
        tags(&def),
        [
            tag("constraint", "error"),
            tag("constraintScope", "parameter")
        ]
    );
    assert_eq!(def["accessLevel"], "Private");
}

#[test]
fn tags_survive_without_source_narrative_or_other_metadata() {
    let body = format!("{PERIOD}{YEARLY}");
    let expected = [
        tag("constraint", "error"),
        tag("message", "Measurement period must be in a single year"),
    ];

    let mut no_narrative = options(LanguageVersion::V2_0);
    no_narrative.narrative = false;
    let (_, compilation) = run_with(no_narrative, &body);
    let def = statement(&json_of(&compilation), "IsYearly");
    assert_eq!(tags(&def), expected);
    assert_eq!(def["annotation"].as_array().map(Vec::len), Some(1));
    assert!(def["annotation"][0].get("s").is_none(), "{def}");

    let mut bare = options(LanguageVersion::V2_0);
    bare.narrative = false;
    bare.result_types = false;
    bare.locators = false;
    bare.local_ids = false;
    bare.signatures = false;
    let (_, compilation) = run_with(bare, &body);
    let def = statement(&json_of(&compilation), "IsYearly");
    assert_eq!(tags(&def), expected);
    assert_eq!(def["expression"]["type"], "SameAs");

    // With narrative, the tags share the definition's one Annotation.
    let (_, compilation) = run(LanguageVersion::V2_0, &body);
    let def = statement(&json_of(&compilation), "IsYearly");
    assert_eq!(tags(&def), expected);
    assert_eq!(def["annotation"].as_array().map(Vec::len), Some(1));
    assert!(def["annotation"][0].get("s").is_some(), "{def}");
}

/// Under 2.0 the value of a constraint's tag is whatever follows it, to the next tag or the end
/// of the comment (spec: 03-developersguide#tags). The translator's reading, kept everywhere else
/// so that a Library has the same tags under both versions, cuts a value at a quotation mark and
/// reads past a `*/` on the line that opens the comment.
#[test]
fn a_message_keeps_its_whole_text() {
    let body = "/*\n\
                @constraint: error\n\
                @message: The \"Measurement Period\" must be valid,\n\
                 * and not end before @2020 (ask me@example.com)\n\
                */\n\
                define Never: false";
    let def = accepted(body, "Never");
    assert_eq!(
        tags(&def),
        [
            tag("constraint", "error"),
            tag(
                "message",
                "The \"Measurement Period\" must be valid,\nand not end before @2020 (ask me@example.com)"
            ),
        ]
    );
    let (_, compilation) = run(LanguageVersion::V1_5, body);
    let def = statement(&json_of(&compilation), "Never");
    assert_eq!(
        tags(&def)[1],
        tag("message", "\"Measurement Period\" must be valid,")
    );
}

#[test]
fn each_comment_before_a_constraint_ends_where_it_closes() {
    let def = accepted(
        "/* @constraint: error */  \n/* @message: Good */\ndefine Never: false",
        "Never",
    );
    assert_eq!(
        tags(&def),
        [tag("constraint", "error"), tag("message", "Good")]
    );
}

#[test]
fn a_quoted_value_does_not_hide_a_constraint() {
    rejects(
        "/* @note: \"example\" @constraint: error */\ndefine Named: 42",
        Code::TypeMismatch,
        "42",
    );
    rejects(
        "/* @constraint: error\n@message: The \"Period\" is wrong @constraintScope: patient */\n\
         define Never: false",
        Code::ConstraintInvalid,
        "@constraintScope",
    );
    // A tag is located where it is, after a mention of its name.
    let (text, compilation) = run(
        LanguageVersion::V2_0,
        "/*\n@note: see (@constraint)\n@constraint: bad\n*/\ndefine Never: false",
    );
    assert_eq!(
        found(&text, &compilation),
        [(
            Code::ConstraintInvalid,
            Severity::Error,
            "@constraint".to_owned()
        )]
    );
    assert_eq!(
        compilation.diagnostics[0].span.range().start,
        text.rfind("@constraint").expect("the tag")
    );
}

#[test]
fn a_false_or_null_constraint_is_not_evaluated() {
    let def = accepted("// @constraint: error\ndefine Never: false", "Never");
    assert_eq!(def["expression"]["type"], "Literal");
    assert_eq!(def["expression"]["value"], "false");

    // `null` satisfies a constraint; it compiles as a Boolean.
    let def = accepted("// @constraint: warning\ndefine Unknown: null", "Unknown");
    assert_eq!(def["resultTypeName"], BOOLEAN);
    assert_eq!(def["expression"]["type"], "As");
    assert_eq!(def["expression"]["operand"]["type"], "Null");

    let def = accepted(&constraint("(Limit > 0) is true and 1 = 2", ""), "InRange");
    assert_eq!(def["expression"]["type"], "And");
}

#[test]
fn a_constraint_may_be_referred_to_like_any_definition() {
    let def = accepted(
        &constraint("Limit > 0", "define Usable: InRange and Limit < 100"),
        "Usable",
    );
    assert_eq!(def["expression"]["operand"][0]["type"], "ExpressionRef");
    assert_eq!(def["expression"]["operand"][0]["name"], "InRange");
    assert_eq!(tags(&def), []);
}

#[test]
fn a_constraint_in_a_specific_context_may_use_parameters() {
    let def = accepted(
        "using M version '1'\n\
         parameter Limit Integer\n\
         context Patient\n\
         // @constraint: error\n\
         define InRange: Limit > 0",
        "InRange",
    );
    assert_eq!(def["context"], "Patient");
    assert_eq!(tags(&def), [tag("constraint", "error")]);
}

#[test]
fn the_severity_must_be_error_or_warning() {
    for comment in [
        "// @constraint: fatal",
        "// @constraint: Error",
        "// @constraint",
        "/* @constraint: */",
        "// @constraint: error warning",
    ] {
        rejects(
            &format!("parameter Limit Integer\n{comment}\ndefine InRange: Limit > 0"),
            Code::ConstraintInvalid,
            "@constraint",
        );
    }
    assert_eq!(Code::ConstraintInvalid.as_str(), "constraint/invalid");
}

#[test]
fn the_body_must_be_boolean() {
    rejects(
        &constraint("Limit + 1", ""),
        Code::TypeMismatch,
        "Limit + 1",
    );
    rejects(
        "// @constraint: error\ndefine Named: 'yes'",
        Code::TypeMismatch,
        "'yes'",
    );
}

#[test]
fn a_constraint_is_an_expression_definition() {
    for declaration in [
        "// @constraint: error\nparameter Limit Integer",
        "// @constraint: error\ndefine function Positive(n Integer): n > 0",
        "// @constraint: error\ncodesystem CS: 'urn:cs'",
        "// @constraint: error\n// @message: Unused\ninclude Shared",
    ] {
        rejects(declaration, Code::ConstraintInvalid, "@constraint");
    }
    // The Library's own tags are those before its header.
    let (text, compilation) = run_with(options(LanguageVersion::V2_0), "define One: 1");
    assert_eq!(found(&text, &compilation), []);
    let text = "// @constraint: error\nlibrary Root\ndefine One: 1";
    let cache = Cache::new(options(LanguageVersion::V2_0));
    let compilation = compile(&Source::new("Root.cql", text), &Sources, &cache);
    assert!(compilation.elm.is_none());
    assert_eq!(
        found(text, &compilation),
        [(
            Code::ConstraintInvalid,
            Severity::Error,
            "@constraint".to_owned()
        )]
    );
}

#[test]
fn a_message_needs_text_and_a_scope_must_be_parameter() {
    rejects(
        "// @constraint: error\n// @message\ndefine Never: false",
        Code::ConstraintInvalid,
        "@message",
    );
    for scope in ["patient", "Parameter", "library"] {
        rejects(
            &format!("// @constraint: error\n// @constraintScope: {scope}\ndefine Never: false"),
            Code::ConstraintInvalid,
            "@constraintScope",
        );
    }
    rejects(
        "// @constraint: error\n// @constraintScope\ndefine Never: false",
        Code::ConstraintInvalid,
        "@constraintScope",
    );
}

#[test]
fn a_tag_is_given_once() {
    for (comment, at) in [
        (
            "// @constraint: error\n// @constraint: warning",
            "@constraint",
        ),
        (
            "// @constraint: error\n// @message: a\n// @message: b",
            "@message",
        ),
        (
            "/* @constraintScope: parameter\n@constraint: error\n@constraintScope: parameter */",
            "@constraintScope",
        ),
    ] {
        let (text, compilation) = run(
            LanguageVersion::V2_0,
            &format!("{comment}\ndefine Never: false"),
        );
        assert!(compilation.elm.is_none());
        assert_eq!(
            found(&text, &compilation),
            [(Code::ConstraintInvalid, Severity::Error, at.to_owned())]
        );
        // The Diagnostic is on the repeat, and labels the first.
        let diagnostic = &compilation.diagnostics[0];
        let first = text.find(at).expect("the first tag");
        let repeat = text.rfind(at).expect("the repeat");
        assert_eq!(diagnostic.span.range().start, repeat);
        assert_eq!(diagnostic.labels.len(), 1);
        assert_eq!(diagnostic.labels[0].span.range().start, first);
    }
}

#[test]
fn a_message_or_scope_without_a_constraint_is_a_warning_and_stays_a_tag() {
    let body = "// @message: Not a constraint\n\
                // @constraintScope: parameter\n\
                define One: 1\n\
                // @message: Nor this\n\
                define function Two(): 2";
    let (text, compilation) = run(LanguageVersion::V2_0, body);
    assert_eq!(
        found(&text, &compilation),
        [
            (
                Code::ConstraintTagIgnored,
                Severity::Warning,
                "@message".to_owned()
            ),
            (
                Code::ConstraintTagIgnored,
                Severity::Warning,
                "@constraintScope".to_owned()
            ),
            (
                Code::ConstraintTagIgnored,
                Severity::Warning,
                "@message".to_owned()
            ),
        ]
    );
    assert_eq!(
        Code::ConstraintTagIgnored.as_str(),
        "constraint/tag-ignored"
    );
    let elm = json_of(&compilation);
    assert_eq!(
        tags(&statement(&elm, "One")),
        [
            tag("message", "Not a constraint"),
            tag("constraintScope", "parameter"),
        ]
    );
    // Not a constraint, so its body is unrestricted.
    assert_eq!(statement(&elm, "One")["expression"]["type"], "Literal");
}

#[test]
fn a_constraint_may_not_retrieve() {
    out_of_scope("exists [Encounter]", "", "[Encounter]");
    out_of_scope(
        "Count([Encounter: Limit]) > Limit",
        "",
        "[Encounter: Limit]",
    );
    // With a model, where the retrieve would otherwise compile.
    rejects(
        "using M version '1'\n\
         context Patient\n\
         // @constraint: error\n\
         define Seen: exists [Encounter]",
        Code::ConstraintOutOfScope,
        "[Encounter]",
    );
    assert_eq!(
        Code::ConstraintOutOfScope.as_str(),
        "constraint/out-of-scope"
    );
}

#[test]
fn a_constraint_may_not_reach_data_through_another_declaration() {
    // An expression that retrieves, directly and at one remove.
    out_of_scope(
        "exists Encounters",
        "define Encounters: [Encounter]",
        "Encounters",
    );
    out_of_scope(
        "Limit > 0 and Any",
        "define Encounters: [Encounter]\ndefine Any: exists Encounters",
        "Any",
    );
    // A function whose body retrieves, called either way.
    let function = "define fluent function Seen(n Integer): Count([Encounter]) > n";
    out_of_scope("Seen(Limit)", function, "Seen");
    out_of_scope("Limit.Seen()", function, "Seen");
}

#[test]
fn a_constraint_may_not_use_the_context_or_its_subject() {
    let model = "using M version '1'\nparameter Limit Integer\ncontext Patient\n";
    rejects(
        &format!("{model}// @constraint: error\ndefine Known: Patient.id is not null"),
        Code::ConstraintOutOfScope,
        "Patient",
    );
    rejects(
        &format!("{model}// @constraint: error\ndefine Adult: AgeInYears() >= Limit"),
        Code::ConstraintOutOfScope,
        "AgeInYears",
    );
}

#[test]
fn a_constraint_may_refer_only_to_local_parameters() {
    // Another expression or function is out of scope even when it reaches no data.
    out_of_scope("Limit > Floor", "define Floor: 0", "Floor");
    out_of_scope(
        "Small(Limit)",
        "define function Small(n Integer): n < 10",
        "Small",
    );
    rejects(
        &constraint_among(
            "codesystem CS: 'urn:cs'\ncode Marker: 'm' from CS",
            "Limit > 0 and Marker is not null",
            "",
        ),
        Code::ConstraintOutOfScope,
        "Marker",
    );
    // An included Library's declarations are not local.
    let include = "include Shared";
    rejects(
        &constraint_among(include, "Limit > Shared.One", ""),
        Code::ConstraintOutOfScope,
        "Shared.One",
    );
    rejects(
        &constraint_among(include, "Limit > Shared.Limit", ""),
        Code::ConstraintOutOfScope,
        "Shared.Limit",
    );
    rejects(
        &constraint_among(include, "Shared.Twice(Limit) > 0", ""),
        Code::ConstraintOutOfScope,
        "Shared.Twice(Limit)",
    );
}

#[test]
fn the_scope_ends_with_the_constraint() {
    // A definition checked on demand from a constraint's neighbour is unrestricted, and so is a
    // definition after one.
    let def = accepted(
        &format!(
            "{}\ndefine After: Limit > Floor and InRange",
            constraint("Limit > 0", "define Floor: 0")
        ),
        "After",
    );
    assert_eq!(def["expression"]["type"], "And");
}

#[test]
fn under_1_5_the_tags_are_ordinary() {
    // No rule applies: the value, the body's type, the scope, and the declaration are free.
    let body = "parameter Limit Integer\n\
                define Floor: 0\n\
                // @constraint: fatal\n\
                // @message\n\
                // @constraintScope: patient\n\
                define Sum: Limit + Floor\n\
                // @constraint: error\n\
                define function Two(): 2\n\
                // @message: Alone\n\
                define One: 1";
    let (_, compilation) = run(LanguageVersion::V1_5, body);
    assert_eq!(compilation.diagnostics, []);
    let elm = json_of(&compilation);
    assert_eq!(
        tags(&statement(&elm, "Sum")),
        [
            tag("constraint", "fatal"),
            ("message".to_owned(), None),
            tag("constraintScope", "patient"),
        ]
    );
    assert_eq!(statement(&elm, "Sum")["expression"]["type"], "Add");
    assert_eq!(tags(&statement(&elm, "Two")), [tag("constraint", "error")]);
    assert_eq!(tags(&statement(&elm, "One")), [tag("message", "Alone")]);

    // The same Library is a set of Diagnostics under 2.0.
    let (_, compilation) = run(LanguageVersion::V2_0, body);
    assert!(compilation.elm.is_none());
    assert!(compilation.has_errors());
}

#[test]
fn a_valid_constraint_compiles_to_the_same_elm_under_both_versions() {
    let body = format!("{PERIOD}{YEARLY}");
    let (_, v1_5) = run(LanguageVersion::V1_5, &body);
    let (_, v2_0) = run(LanguageVersion::V2_0, &body);
    assert_eq!(json_of(&v1_5), json_of(&v2_0));
}
