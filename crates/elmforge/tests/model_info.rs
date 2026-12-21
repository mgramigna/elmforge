//! Model Infos through the public compile seam: what loads, and the Diagnostic each bad one gets.
//! The corpus covers the same rules against Oracles; a rejected case there checks only that
//! Elmforge rejects it too.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;

use elmforge::{
    Cache, Code, Compilation, LanguageVersion, LibraryRequest, ModelInfoRequest, Options, Resolver,
    Severity, Source, compile, to_json,
};

/// A Model Info request as the Resolver saw it: name, namespace, URL and version.
type Request = (String, Option<String>, Option<String>, Option<String>);

/// Serves sources by `<name>-<version>`, then `<name>`, each prefixed with `<namespace>.` when the
/// request has one, and records every Model Info request.
#[derive(Default)]
struct Sources {
    models: HashMap<String, String>,
    libraries: HashMap<String, String>,
    requests: RefCell<Vec<Request>>,
}

impl Sources {
    fn model(mut self, name: &str, xml: impl Into<String>) -> Self {
        self.models.insert(name.to_owned(), xml.into());
        self
    }

    fn library(mut self, name: &str, text: &str) -> Self {
        self.libraries.insert(name.to_owned(), text.to_owned());
        self
    }
}

impl Resolver for Sources {
    fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
        self.requests.borrow_mut().push(model_request(
            request.name,
            request.namespace,
            request.url,
            request.version,
        ));
        let name = match request.namespace {
            Some(namespace) => format!("{namespace}.{}", request.name),
            None => request.name.to_owned(),
        };
        let versioned = format!("{name}-{}", request.version.unwrap_or_default());
        [versioned, name]
            .into_iter()
            .find_map(|key| Some(Source::new(format!("{key}.xml"), self.models.get(&key)?)))
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        Some(Source::new(
            format!("{}.cql", request.name),
            self.libraries.get(request.name)?,
        ))
    }
}

/// A Model Info named `name`, at `version`, with `body` inside.
fn info(name: &str, version: &str, body: &str) -> String {
    format!(
        "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         name=\"{name}\" version=\"{version}\" url=\"urn:{name}\">{body}</modelInfo>"
    )
}

fn class(name: &str) -> String {
    format!("<typeInfo xsi:type=\"ClassInfo\" name=\"{name}\" baseType=\"System.Any\"/>")
}

fn requires(name: &str, version: &str) -> String {
    format!("<requiredModelInfo name=\"{name}\" version=\"{version}\"/>")
}

fn run(sources: &Sources, cache: &Cache, text: &str) -> Compilation {
    compile(
        &Source::new("Test.cql", format!("library Test\n{text}")),
        sources,
        cache,
    )
}

/// Each Diagnostic's code, the source text it points at, and the sources its labels are in.
fn found(compilation: &Compilation, text: &str) -> Vec<(Code, String, Vec<String>)> {
    let text = format!("library Test\n{text}");
    compilation
        .diagnostics
        .iter()
        .map(|d| {
            (
                d.code,
                text[d.span.range()].to_owned(),
                d.labels
                    .iter()
                    .map(|l| l.span.source.as_str().to_owned())
                    .collect(),
            )
        })
        .collect()
}

/// Compiles `text` and checks that it gets exactly one Diagnostic, an error with `code` on `at`,
/// labelled in `labels`.
#[track_caller]
fn rejects(sources: &Sources, text: &str, code: Code, at: &str, labels: &[&str]) {
    assert_rejection(
        &run(sources, &Cache::default(), text),
        text,
        code,
        at,
        labels,
    );
}

#[track_caller]
fn assert_rejection(compilation: &Compilation, text: &str, code: Code, at: &str, labels: &[&str]) {
    assert!(compilation.elm.is_none());
    assert_eq!(
        found(compilation, text),
        [(
            code,
            at.to_owned(),
            labels.iter().map(|&l| l.to_owned()).collect()
        )],
        "{:#?}",
        compilation.diagnostics
    );
}

#[test]
fn a_model_that_is_not_found_is_reported_once() {
    rejects(
        &Sources::default(),
        "using M version '1'\ndefine A: null as M.T\ndefine B: null as Unqualified",
        Code::ModelNotFound,
        "using M version '1'",
        &[],
    );
}

#[test]
fn a_version_must_match_exactly() {
    let sources = Sources::default().model("M", info("M", "1.0", &class("T")));
    for version in ["1", "1.0.0", "2.0"] {
        let using = format!("using M version '{version}'");
        rejects(
            &sources,
            &using,
            Code::ModelVersionMismatch,
            &using,
            &["M.xml"],
        );
    }
    for using in ["using M version '1.0'", "using M"] {
        let compilation = run(&sources, &Cache::default(), using);
        assert!(compilation.diagnostics.is_empty());
    }
}

#[test]
fn a_version_of_an_unversioned_model_does_not_match() {
    let xml = info("M", "1", "").replace(" version=\"1\"", "");
    rejects(
        &Sources::default().model("M", xml),
        "using M version '1'",
        Code::ModelVersionMismatch,
        "using M version '1'",
        &["M.xml"],
    );
}

#[test]
fn a_model_info_for_another_model_is_rejected() {
    rejects(
        &Sources::default().model("M", info("N", "1", "")),
        "using M",
        Code::ModelNameMismatch,
        "using M",
        &["M.xml"],
    );
}

#[test]
fn the_built_in_system_version_is_checked() {
    rejects(
        &Sources::default(),
        "using System version '2'",
        Code::ModelVersionMismatch,
        "using System version '2'",
        &[],
    );
    rejects(
        &Sources::default().model("M", info("M", "1", &requires("System", "2"))),
        "using M",
        Code::ModelVersionMismatch,
        "using M",
        &["M.xml"],
    );
}

#[test]
fn one_version_per_model() {
    let sources = Sources::default()
        .model("M-1", info("M", "1", &class("T")))
        .model("M-2", info("M", "2", &class("T")))
        .model("M", info("M", "2", &class("T")))
        .model("N", info("N", "1", &requires("M", "2")))
        .library("Lib", "library Lib\nusing M version '2'\ndefine B: 1");
    for second in ["using M version '2'", "using M", "using N"] {
        let text = format!("using M version '1'\n{second}");
        rejects(
            &sources,
            &text,
            Code::ModelVersionConflict,
            second,
            &["Test.cql"],
        );
    }
    // An unversioned request that finds the version in use is no conflict.
    let compilation = run(
        &sources,
        &Cache::default(),
        "using M version '2'\nusing N\nusing M",
    );
    assert!(compilation.diagnostics.is_empty());

    // The same conflict through an included Library, checked in this compile or an earlier one.
    let cache = Cache::default();
    for warm in [false, true] {
        if warm {
            assert!(run(&sources, &cache, "include Lib").diagnostics.is_empty());
        }
        let compilation = run(&sources, &cache, "using M version '1'\ninclude Lib");
        let diagnostics = &compilation.diagnostics;
        assert_eq!(diagnostics.len(), 1, "{diagnostics:#?}");
        let diagnostic = &diagnostics[0];
        assert_eq!(diagnostic.code, Code::ModelVersionConflict);
        assert_eq!(diagnostic.span.source.as_str(), "Lib.cql");
        assert_eq!(diagnostic.labels[0].span.source.as_str(), "Test.cql");
    }
    // Which compile hit the conflict leaves no trace in the cache.
    assert!(run(&sources, &cache, "include Lib").diagnostics.is_empty());
}

#[test]
fn requirements_are_followed_and_reported_at_the_using() {
    let chain = Sources::default().model("M", info("M", "1", &requires("N", "1")));
    rejects(
        &chain,
        "using M",
        Code::ModelNotFound,
        "using M",
        &["M.xml"],
    );

    let cycle = Sources::default()
        .model("M", info("M", "1", &requires("N", "1")))
        .model("N", info("N", "1", &requires("O", "1")))
        .model("O", info("O", "1", &requires("M", "1")));
    rejects(
        &cycle,
        "using M",
        Code::ModelInfoCycle,
        "using M",
        &["O.xml", "N.xml", "M.xml"],
    );

    let broken = Sources::default()
        .model("M", info("M", "1", &requires("N", "1")))
        .model("N", "<oops>");
    rejects(
        &broken,
        "using M",
        Code::ModelInfoMalformed,
        "using M",
        &["N.xml", "M.xml"],
    );
}

#[test]
fn a_required_model_is_not_declared_by_it() {
    let sources = Sources::default()
        .model("M", info("M", "1", &requires("N", "1")))
        .model("N", info("N", "1", &class("T")));
    for name in ["N.T", "T"] {
        let text = format!("using M\ndefine A: null as {name}");
        let at = name.split('.').next().unwrap();
        rejects(&sources, &text, Code::UnresolvedName, at, &[]);
    }
}

#[test]
fn bad_model_infos_are_malformed() {
    let body = |body: &str| info("M", "1", body);
    let deep = format!(
        "{}<x/>{}",
        "<elementTypeSpecifier xsi:type=\"ListTypeSpecifier\">".repeat(300),
        "</elementTypeSpecifier>".repeat(300)
    );
    let deep_name = format!("{}X{}", "List&lt;".repeat(300), "&gt;".repeat(300));
    let element = |inner: &str| {
        body(&format!(
            "<typeInfo xsi:type=\"ClassInfo\" name=\"T\"><element name=\"e\">{inner}</element>\
             </typeInfo>"
        ))
    };
    let cases = [
        String::new(),
        "not xml".to_owned(),
        "<modelInfo".to_owned(),
        "<a/><b/>".to_owned(),
        "<modelInfo name=\"M\" version=\"1\" url=\"u\"/>".to_owned(),
        "<!DOCTYPE m [<!ENTITY a \"b\">]><m>&a;</m>".to_owned(),
        body("").replace(" url=\"urn:M\"", ""),
        body("<requiredModelInfo/>"),
        body("<typeInfo name=\"T\"/>"),
        body("<typeInfo xsi:type=\"Nope\" name=\"T\"/>"),
        body("<typeInfo xsi:type=\"p:ClassInfo\" name=\"T\"/>"),
        body("<typeInfo xsi:type=\"ListTypeSpecifier\" name=\"T\"/>"),
        body("<typeInfo xsi:type=\"ClassInfo\"/>"),
        body("<typeInfo xsi:type=\"ClassInfo\" name=\"T\"><element/></typeInfo>"),
        body("<typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"M.U\"/>"),
        body("<typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"N.U\"/>"),
        body("<typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"M.T\"/>"),
        body("<typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"List&lt;M.T&gt;\"/>"),
        body("<typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"List&lt;M.T\"/>"),
        element("<elementTypeSpecifier/>"),
        element("<elementTypeSpecifier xsi:type=\"ClassInfo\"/>"),
        element("<elementTypeSpecifier xsi:type=\"NamedTypeSpecifier\"/>"),
        element("<elementTypeSpecifier xsi:type=\"IntervalTypeSpecifier\"/>"),
        element(&deep),
        element("").replace("name=\"e\"", &format!("name=\"e\" type=\"{deep_name}\"")),
        // Not read by the checker, but an unknown type anywhere is an error.
        body("<conversionInfo><fromTypeSpecifier xsi:type=\"Nope\"/></conversionInfo>"),
    ];
    for xml in cases {
        let sources = Sources::default().model("M", xml.clone());
        let compilation = run(
            &sources,
            &Cache::default(),
            "using M\ndefine A: null as M.T",
        );
        let diagnostics = &compilation.diagnostics;
        assert_eq!(diagnostics.len(), 1, "{xml}: {diagnostics:#?}");
        let diagnostic = &diagnostics[0];
        assert_eq!(diagnostic.code, Code::ModelInfoMalformed, "{xml}");
        assert_eq!(diagnostic.span.source.as_str(), "Test.cql", "{xml}");
        let label = &diagnostic.labels[0].span;
        assert_eq!(label.source.as_str(), "M.xml", "{xml}");
        assert!(xml.get(label.range()).is_some(), "{xml}: {label:?}");
    }
}

#[test]
fn the_label_of_malformed_xml_is_where_it_breaks() {
    let xml = "<a>\n  <é></b>\n</a>";
    let sources = Sources::default().model("M", xml);
    let compilation = run(&sources, &Cache::default(), "using M");
    let start = compilation.diagnostics[0].labels[0].span.range().start;
    assert!(xml[start..].starts_with("</b>"), "{}", &xml[start..]);
}

#[test]
fn unsupported_model_infos_say_so() {
    let target = info("M", "1", "").replace(" url=", " targetUrl=\"urn:t\" url=");
    let generic = info(
        "M",
        "1",
        "<typeInfo xsi:type=\"ClassInfo\" name=\"G&lt;T&gt;\"/>",
    );
    for xml in [target, generic] {
        rejects(
            &Sources::default().model("M", xml),
            "using M",
            Code::Unsupported,
            "using M",
            &["M.xml"],
        );
    }
}

#[test]
fn an_unresolved_element_type_warns_where_it_is_first_read() {
    let sources = Sources::default().model(
        "M",
        info(
            "M",
            "1",
            "<typeInfo xsi:type=\"ClassInfo\" name=\"T\">\
             <element name=\"odd\" elementType=\"M.Nope\"/>\
             <element name=\"odds\" elementType=\"List&lt;M.Nope&gt;\"/>\
             <element name=\"unread\" elementType=\"M.Nope\"/></typeInfo>",
        ),
    );
    let cache = Cache::default();
    let text = "using M\ndefine function F(t M.T): t.odd\ndefine function G(t M.T): t.odd\n\
                define function H(t M.T): t.odds";
    // Reported on every compile, although the cache resolves the elements once.
    for _ in 0..2 {
        let compilation = run(&sources, &cache, text);
        assert!(
            compilation
                .diagnostics
                .iter()
                .all(|d| d.severity == Severity::Warning)
        );
        let warning = |at: &str| {
            (
                Code::ModelElementUnresolved,
                at.to_owned(),
                vec!["M.xml".to_owned()],
            )
        };
        assert_eq!(found(&compilation, text), [warning("odd"), warning("odds")]);
        let json = to_json(&compilation.elm.unwrap());
        assert_eq!(json.matches("\"path\":\"odd").count(), 3, "{json}");
        assert!(!json.contains("ListTypeSpecifier"), "{json}");
    }
}

/// A Model Info whose `T` has a choice `c` of `A` and `B`, and prohibited elements.
fn choices() -> Sources {
    Sources::default().model(
        "M",
        info(
            "M",
            "1",
            "<typeInfo xsi:type=\"ClassInfo\" name=\"A\">\
             <element name=\"a\" elementType=\"System.String\"/>\
             <element name=\"no\" elementType=\"System.String\" prohibited=\"true\"/></typeInfo>\
             <typeInfo xsi:type=\"ClassInfo\" name=\"B\">\
             <element name=\"b\" elementType=\"System.Integer\"/>\
             <element name=\"no\" elementType=\"System.String\"/>\
             <element name=\"gone\" elementType=\"M.Gone\"/></typeInfo>\
             <typeInfo xsi:type=\"ClassInfo\" name=\"T\" baseType=\"M.A\"><element name=\"c\">\
             <elementTypeSpecifier xsi:type=\"ChoiceTypeSpecifier\">\
             <choice xsi:type=\"NamedTypeSpecifier\" namespace=\"M\" name=\"A\"/>\
             <choice namespace=\"M\" name=\"B\"/></elementTypeSpecifier></element></typeInfo>",
        ),
    )
}

#[test]
fn element_access_reports_at_the_element() {
    let sources = choices();
    for (body, code, at) in [
        ("t.no", Code::ProhibitedElement, "no"),
        ("t.c.no", Code::ProhibitedElement, "no"),
        ("{ t }.no", Code::ProhibitedElement, "no"),
        ("{ t }.where(no = 'a')", Code::ProhibitedElement, "no"),
        ("M.T { no: 'a' }", Code::ProhibitedElement, "no"),
        ("t.c.nope", Code::UnknownElement, "nope"),
        ("{ t }.nope", Code::UnknownElement, "nope"),
        ("{ t }.where(nope = 1)", Code::UnresolvedName, "nope"),
        (
            "t.c as System.Integer",
            Code::TypeMismatch,
            "t.c as System.Integer",
        ),
        ("t.c.as(Integer)", Code::TypeMismatch, "t.c.as(Integer)"),
        ("t.as(1)", Code::TypeMismatch, "1"),
        ("t.as('M.Nope')", Code::UnresolvedName, "'M.Nope'"),
        ("t.where()", Code::NoMatchingOverload, "where"),
        ("{ t }.where(1)", Code::TypeMismatch, "1"),
        ("t.aggregate(1)", Code::NoMatchingOverload, "aggregate"),
        ("t.replace('a', 'b')", Code::UnresolvedName, "replace"),
    ] {
        let text = format!("using M\ndefine function F(t M.T): {body}");
        let compilation = run(&sources, &Cache::default(), &text);
        let found = found(&compilation, &text);
        assert!(compilation.elm.is_none(), "{body}");
        assert_eq!(found, [(code, at.to_owned(), found[0].2.clone())], "{body}");
    }
}

#[test]
fn an_unresolved_element_of_a_choice_warns_once() {
    let text = "using M\ndefine function F(t M.T): t.c.gone\ndefine function G(t M.T): t.c.gone";
    let compilation = run(&choices(), &Cache::default(), text);
    assert!(compilation.elm.is_some());
    let [(code, at, _)] = found(&compilation, text).try_into().unwrap();
    assert_eq!((code, at.as_str()), (Code::ModelElementUnresolved, "gone"));
}

#[test]
fn a_mismatch_on_model_types_is_reported() {
    let body = format!("{}{}", class("T"), class("U"));
    let sources = Sources::default().model("M", info("M", "1", &body));
    for (body, code, at) in [
        ("t = 1", Code::NoMatchingOverload, "t = 1"),
        ("t & 'a'", Code::TypeMismatch, "t"),
        ("if t then 1 else 2", Code::TypeMismatch, "t"),
        (
            "convert t to Integer",
            Code::TypeMismatch,
            "convert t to Integer",
        ),
        (
            "{ t }.where($this = 1)",
            Code::NoMatchingOverload,
            "$this = 1",
        ),
        ("({ t }) T sort asc", Code::TypeMismatch, "asc"),
    ] {
        let text = format!("using M\ndefine function X(t M.T): {body}");
        rejects(&sources, &text, code, at, &[]);
    }
    let text = "using M\ndefine function F(u M.U, v M.U): 1\ndefine function X(t M.T): F(t, t)";
    rejects(&sources, text, Code::NoMatchingOverload, "F", &["Test.cql"]);
}

/// A Model Info whose `T` converts to Boolean, and `S`, its subtype, with it.
fn converting(function: &str) -> Sources {
    let body = format!(
        "{}<typeInfo xsi:type=\"ClassInfo\" name=\"S\" baseType=\"M.T\"/>\
         <conversionInfo functionName=\"{function}\" fromType=\"M.T\" \
         toType=\"System.Boolean\"/>",
        class("T")
    );
    Sources::default()
        .model("M", info("M", "1", &body))
        .library(
            "Helpers",
            "library Helpers\nusing M\ndefine function ToBoolean(t M.T): true\n\
             define private function Hidden(t M.T): true\ndefine function Wrong(t M.T): 1\n\
             define function Failed(t M.T): Nope",
        )
}

#[test]
fn a_conversion_calls_the_function_that_the_model_names() {
    let text = "using M\ninclude Helpers called H\n\
                define function F(s M.S): not s\n\
                define function G(s M.S): ({ s }) X where X return X";
    let sources = converting("Helpers.ToBoolean").library(
        "Helpers",
        "library Helpers\nusing M\ndefine function ToBoolean(t M.T): true",
    );
    let compilation = run(&sources, &Cache::default(), text);
    let json = to_json(&compilation.elm.unwrap());
    assert_eq!(json.matches("\"libraryName\":\"H\"").count(), 2, "{json}");
}

#[test]
fn a_conversion_without_its_function_is_an_error() {
    let include = "include Helpers";
    for (function, include) in [
        ("Helpers.ToBoolean", ""),
        ("Helpers.Missing", include),
        ("Helpers.Hidden", include),
        ("Helpers.Wrong", include),
    ] {
        // `Failed` would report its own error.
        let sources = converting(function).library(
            "Helpers",
            "library Helpers\nusing M\ndefine function ToBoolean(t M.T): true\n\
             define private function Hidden(t M.T): true\ndefine function Wrong(t M.T): 1",
        );
        let text = format!("using M\n{include}\ndefine function F(t M.T): not t");
        rejects(&sources, &text, Code::ConversionUnavailable, "t", &[]);
    }
    // A function that failed is reported in its own Library alone.
    let text = "using M\ninclude Helpers\ndefine function F(t M.T): not t";
    let compilation = run(&converting("Helpers.Failed"), &Cache::default(), text);
    let codes: Vec<Code> = compilation.diagnostics.iter().map(|d| d.code).collect();
    assert_eq!(codes, [Code::UnresolvedName]);
    assert!(compilation.elm.is_none());
}

#[test]
fn a_parameter_default_cannot_convert_by_a_function() {
    let text = "using M\ninclude Helpers\nparameter P Boolean default M.T { }";
    let sources = converting("Helpers.ToBoolean").library(
        "Helpers",
        "library Helpers\nusing M\ndefine function ToBoolean(t M.T): true",
    );
    let compilation = run(&sources, &Cache::default(), text);
    assert!(compilation.elm.is_none());
}

#[test]
fn conversions_must_be_unambiguous() {
    let conversion = |function: &str| {
        format!(
            "<conversionInfo functionName=\"{function}\" fromType=\"M.T\" \
             toType=\"System.Boolean\"/>"
        )
    };
    // Within one Model Info.
    let body = format!("{}{}{}", class("T"), conversion("H.A"), conversion("H.B"));
    let sources = Sources::default().model("M", info("M", "1", &body));
    rejects(
        &sources,
        "using M",
        Code::ModelInfoMalformed,
        "using M",
        &["M.xml"],
    );
    // Between two, unless they agree.
    for (function, conflicts) in [("H.A", false), ("H.B", true)] {
        let body = format!("{}{}", class("T"), conversion("H.A"));
        let other = format!("{}{}", requires("M", "1"), conversion(function));
        let sources = Sources::default()
            .model("M", info("M", "1", &body))
            .model("N", info("N", "1", &other));
        let text = "using M version '1'\nusing N";
        if conflicts {
            rejects(&sources, text, Code::AmbiguousConversion, "using N", &[]);
        } else {
            let compilation = run(&sources, &Cache::default(), text);
            assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
        }
    }
}

/// Of many conflicts, the one that the later model declares first is reported.
#[test]
fn the_first_of_many_ambiguous_conversions_is_reported() {
    let names: Vec<String> = (0..40).map(|n| format!("T{}", (n * 17 + 5) % 40)).collect();
    let conversions = |library: &str| -> String {
        let conversion = |name: &String| {
            format!(
                "<conversionInfo functionName=\"{library}.F{name}\" fromType=\"M.{name}\" \
                 toType=\"System.Boolean\"/>"
            )
        };
        names.iter().map(conversion).collect()
    };
    let classes: String = names.iter().map(|name| class(name)).collect();
    let sources = Sources::default()
        .model(
            "M",
            info("M", "1", &format!("{classes}{}", conversions("H"))),
        )
        .model(
            "N",
            info(
                "N",
                "1",
                &format!("{}{}", requires("M", "1"), conversions("G")),
            ),
        );
    for _ in 0..8 {
        let cache = Cache::default();
        // Other types on the cache first, so that type ids differ.
        run(&sources, &cache, "using N");
        let compilation = run(&sources, &cache, "using M version '1'\nusing N");
        assert_eq!(compilation.diagnostics.len(), 1);
        let diagnostic = &compilation.diagnostics[0];
        assert_eq!(diagnostic.code, Code::AmbiguousConversion);
        assert!(
            diagnostic.message.ends_with("one by `G.FT5`"),
            "{}",
            diagnostic.message
        );
    }
}

#[test]
fn a_conversion_must_be_well_formed() {
    for conversion in [
        "<conversionInfo functionName=\"F\" fromType=\"M.T\" toType=\"System.Boolean\"/>",
        "<conversionInfo functionName=\"H.F\" fromType=\"M.T\"/>",
        "<conversionInfo functionName=\"H.F\" fromType=\"M.Nope\" toType=\"System.Boolean\"/>",
        "<contextInfo name=\"C\"/>",
        "<contextInfo name=\"C\"><contextType namespace=\"M\" name=\"Nope\"/></contextInfo>",
    ] {
        let body = format!("{}{conversion}", class("T"));
        let sources = Sources::default().model("M", info("M", "1", &body));
        rejects(
            &sources,
            "using M",
            Code::ModelInfoMalformed,
            "using M",
            &["M.xml"],
        );
    }
}

/// A Model Info with a context `T`.
fn with_context() -> Sources {
    let body = format!(
        "{}{}<contextInfo name=\"T\" keyElement=\"id\">\
         <contextType namespace=\"M\" name=\"T\"/></contextInfo>",
        class("T"),
        class("U")
    );
    Sources::default()
        .model("M", info("M", "1", &body))
        .library(
            "L",
            "library L\nusing M\ndefine Any: 1\ncontext T\ndefine InT: 2",
        )
}

#[test]
fn contexts_come_from_the_models_used() {
    for (context, code, at) in [
        ("Nope", Code::UnresolvedName, "Nope"),
        ("N.T", Code::UnresolvedName, "T"),
        ("U", Code::UnresolvedName, "U"),
    ] {
        let text = format!("using M\ncontext {context}\ndefine A: 1");
        rejects(&with_context(), &text, code, at, &[]);
    }
}

#[test]
fn a_context_that_fails_is_reported_once_and_silences_its_references() {
    let text =
        "using M\ncontext Nope\ndefine A: 1\ncontext T\ndefine B: A\ncontext Nope\ndefine C: B";
    rejects(&with_context(), text, Code::UnresolvedName, "Nope", &[]);
    // A qualified name that is not the first of its name is still checked.
    let text = "using M\ncontext T\ndefine A: 1\ncontext N.T\ndefine B: 2";
    let compilation = run(&with_context(), &Cache::default(), text);
    assert_eq!(codes(&compilation), [Code::UnresolvedName]);
}

#[test]
fn specific_contexts_refer_only_to_themselves_and_unfiltered() {
    let text = "using M\ninclude L\ndefine A: 1\ncontext T\ndefine B: A + L.Any + L.InT\n\
                define C: T\ncontext M.T\ndefine D: B\ncontext Unfiltered\n\
                define E: First(B) + First(L.InT)\ncontext M.Unfiltered\ndefine F: First(T).id";
    let compilation = run(&with_context(), &Cache::default(), text);
    assert!(
        !codes(&compilation).contains(&Code::ContextMismatch),
        "{:?}",
        compilation.diagnostics
    );
    let sources = Sources::default()
        .model(
            "M",
            info("M", "1", &format!(
                "{}{}{}{}",
                class("T"),
                class("U"),
                "<contextInfo name=\"T\"><contextType namespace=\"M\" name=\"T\"/></contextInfo>",
                "<contextInfo name=\"U\"><contextType namespace=\"M\" name=\"U\"/></contextInfo>"
            )),
        )
        .library("L", "library L\nusing M\ncontext T\ndefine InT: 2");
    for (body, at) in [
        ("context T\ndefine A: 1\ncontext U\ndefine B: A", "A"),
        ("context T\ncontext U\ndefine B: T", "T"),
        ("context U\ndefine B: L.InT", "L.InT"),
        (
            "context T\ndefine A: 1\ncontext U\ndefine function F(): A",
            "A",
        ),
    ] {
        let text = format!("using M\ninclude L\n{body}");
        rejects(&sources, &text, Code::ContextMismatch, at, &[]);
    }
}

/// A Model Info with strict retrieve typing, or without, whose context `T` has a birth date.
fn retrievable(strict: bool) -> Sources {
    let model = format!(
        "<modelInfo xmlns=\"urn:hl7-org:elm-modelinfo:r1\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" name=\"M\" version=\"1\" \
         url=\"urn:M\" strictRetrieveTyping=\"{strict}\">\
         <typeInfo xsi:type=\"ClassInfo\" name=\"T\" retrievable=\"true\" primaryCodePath=\"c\">\
         <element name=\"c\" elementType=\"System.Code\"/>\
         <element name=\"n\" elementType=\"System.Integer\"/>\
         <element name=\"v\" elementType=\"System.ValueSet\"/>\
         <element name=\"b\" elementType=\"System.Date\"/></typeInfo>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"U\" retrievable=\"1\"/>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"W\"/>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"S\" baseType=\"M.T\" retrievable=\"true\"/>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"V\" retrievable=\"true\"/>\
         {}{}\
         <contextInfo name=\"T\" birthDateElement=\"b\"><contextType namespace=\"M\" name=\"T\"/></contextInfo>\
         <contextInfo name=\"U\"><contextType namespace=\"M\" name=\"U\"/></contextInfo>\
         </modelInfo>",
        choice("X", ["Integer", "String", "Boolean", "Decimal"]),
        choice("Y", ["Code", "ValueSet", "Boolean", "Decimal"]),
    );
    Sources::default().model("M", model)
}

/// A class `name` whose primary code path is a choice of these System types.
fn choice(name: &str, types: [&str; 4]) -> String {
    let choices = types.map(|ty| {
        format!("<choice xsi:type=\"NamedTypeSpecifier\" namespace=\"System\" name=\"{ty}\"/>")
    });
    format!(
        "<typeInfo xsi:type=\"ClassInfo\" name=\"{name}\" retrievable=\"true\" primaryCodePath=\"c\">\
         <element name=\"c\"><elementTypeSpecifier xsi:type=\"ChoiceTypeSpecifier\">{}\
         </elementTypeSpecifier></element></typeInfo>",
        choices.concat()
    )
}

#[test]
fn retrieves_are_checked_against_the_model() {
    for (body, code, at) in [
        ("define A: [W]", Code::NotRetrievable, "W"),
        (
            "define A: [System.Code]",
            Code::NotRetrievable,
            "System.Code",
        ),
        ("define A: [U: \"VS\"]", Code::CodePathMissing, "U"),
        ("define A: [T: x in \"VS\"]", Code::UnknownElement, "x"),
        ("define A: [T: c.x in \"VS\"]", Code::UnknownElement, "x"),
        ("define A: [T: c[0] in \"VS\"]", Code::TypeMismatch, "0"),
        ("define A: [T: \"Nope\"]", Code::UnresolvedName, "\"Nope\""),
        ("define A: [T: n in \"VS\"]", Code::TerminologyMismatch, "n"),
        ("parameter P default [T]", Code::NonConstantDefault, "[T]"),
        ("define A: [T].c", Code::UnexpectedToken, "."),
        ("define A: start of [T]", Code::UnexpectedToken, "["),
        ("define A: [U -> T]", Code::UnresolvedName, "U"),
        ("define A: [Date -> T]", Code::UnresolvedName, "Date"),
        ("define A: [\"VS\".f() -> T]", Code::UnexpectedToken, "("),
    ] {
        let text = format!("using M\nvalueset \"VS\": 'urn:vs'\n{body}");
        rejects(&retrievable(true), &text, code, at, &[]);
    }
}

#[test]
fn a_mismatched_terminology_is_a_warning_without_strict_retrieve_typing() {
    let text = "using M\nvalueset \"VS\": 'urn:vs'\ndefine A: [T: n in \"VS\"]";
    let compilation = run(&retrievable(false), &Cache::default(), text);
    assert!(compilation.elm.is_some(), "{:?}", compilation.diagnostics);
    assert_eq!(codes(&compilation), [Code::TerminologyMismatch]);
    assert_eq!(compilation.diagnostics[0].severity, Severity::Warning);
}

#[test]
fn a_related_context_is_one_value_with_a_context_id() {
    for (value, valid) in [
        ("null", true),
        ("'id'", true),
        ("First([T])", true),
        ("First([S])", true),
        ("if true then First([T]) else {1}", true),
        ("[T]", false),
        ("{'id'}", false),
        ("First([V])", false),
        ("First([T]).c", false),
        ("Tuple { id: 'id' }", false),
        ("Interval['a', 'b']", false),
        ("if true then First([V]) else {1}", false),
    ] {
        let text = format!("using M\ncontext T\ndefine C: {value}\ndefine A: [C -> T]");
        let compilation = run(&retrievable(true), &Cache::default(), &text);
        let invalid = codes(&compilation).contains(&Code::InvalidRelatedContext);
        assert_eq!(compilation.elm.is_some(), valid, "{value}");
        assert_eq!(invalid, !valid, "{value}");
    }
    // Outside the context, its subject is a list.
    let text = "using M\ncontext T\ncontext Unfiltered\ndefine A: [T -> U]";
    rejects(
        &retrievable(true),
        text,
        Code::InvalidRelatedContext,
        "T",
        &[],
    );
    let text = "using M\ndefine A: 'id'\nparameter P default [A -> T]";
    let compilation = run(&retrievable(true), &Cache::default(), text);
    assert!(compilation.elm.is_none());
}

#[test]
fn a_choice_code_path_expands_to_each_alternative() {
    let text =
        "using M\ncodesystem \"S\": 'urn:s'\ncode \"C\": 'c' from \"S\"\ndefine A: [X: \"C\"]";
    let compilation = run(&retrievable(false), &Cache::default(), text);
    let json = to_json(compilation.elm.as_ref().unwrap());
    // ((1 union 2) union (3 union 4)), as a chain of `union` nests.
    assert_eq!(json.matches("\"type\":\"Union\"").count(), 3);
    assert_eq!(json.matches("\"type\":\"Retrieve\"").count(), 4);
    // Reported once, not once per alternative.
    assert_eq!(codes(&compilation), [Code::TerminologyMismatch]);
    let compilation = run(&retrievable(true), &Cache::default(), text);
    assert!(compilation.elm.is_none());
    assert_eq!(codes(&compilation), [Code::TerminologyMismatch]);
    // A value set alternative compares a code by an implicit `~contains`, which needs CQL 2.0
    // (tests/retrieve_comparators.rs); compared with a value set, it is not supported.
    rejects(
        &retrievable(false),
        &text.replace("[X:", "[Y:"),
        Code::LanguageVersionRequired,
        "\"C\"",
        &[],
    );
    rejects(
        &retrievable(false),
        "using M\nvalueset \"VS\": 'urn:vs'\ndefine A: [Y: \"VS\"]",
        Code::Unsupported,
        "Y",
        &[],
    );
}

#[test]
fn age_functions_need_a_context_with_a_birth_date() {
    for (body, expected) in [
        ("context T\ndefine A: AgeInYears()", None),
        ("define A: AgeInYears()", Some(Code::BirthDateUnavailable)),
        (
            "context U\ndefine A: AgeInYearsAt(Today())",
            Some(Code::BirthDateUnavailable),
        ),
        (
            "context T\ncontext Unfiltered\ndefine A: AgeInYears()",
            Some(Code::BirthDateUnavailable),
        ),
        (
            "context T\ndefine A: AgeInYears(1)",
            Some(Code::NoMatchingOverload),
        ),
        (
            "context T\ndefine A: AgeInYearsAt(null)",
            Some(Code::AmbiguousCall),
        ),
        (
            "context T\ndefine A: CalculateAge(Today())",
            Some(Code::UnresolvedName),
        ),
    ] {
        let text = format!("using M\n{body}");
        let compilation = run(&retrievable(true), &Cache::default(), &text);
        assert_eq!(codes(&compilation), Vec::from_iter(expected), "{body}");
    }
}

fn codes(compilation: &Compilation) -> Vec<Code> {
    compilation.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn ambiguous_type_names_are_errors() {
    let body = format!("{}{}", class("T"), class("Quantity"));
    let sources = Sources::default()
        .model("M", info("M", "1", &body))
        .model("N", info("N", "1", &class("T")));
    let ambiguous = |text: &str, at| rejects(&sources, text, Code::AmbiguousTypeName, at, &[]);
    ambiguous("using M\nusing N\ndefine A: null as T", "T");
    ambiguous(
        "using System\nusing M\ndefine A: null as Quantity",
        "Quantity",
    );
    ambiguous(
        "using M\nusing System\ndefine A: null as Quantity",
        "Quantity",
    );
    let compilation = run(
        &sources,
        &Cache::default(),
        "using M\ndefine A: null as Quantity\ndefine B: null as System.Quantity\n\
         define C: null as Code",
    );
    let json = to_json(&compilation.elm.unwrap());
    assert!(json.contains("{urn:M}Quantity"), "{json}");
    assert!(
        json.contains("{urn:hl7-org:elm-types:r1}Quantity"),
        "{json}"
    );
}

#[test]
fn model_names_share_the_library_namespace() {
    let sources = Sources::default().model("M", info("M", "1", ""));
    rejects(
        &sources,
        "using M\ndefine M: 1",
        Code::DuplicateName,
        "M",
        &["Test.cql"],
    );
    rejects(
        &sources,
        "define System: 1",
        Code::DuplicateName,
        "System",
        &[],
    );
    rejects(
        &sources,
        "using M\ndefine A: M",
        Code::UnresolvedName,
        "M",
        &[],
    );
}

#[test]
fn a_model_is_read_once_per_cache() {
    let sources = Sources::default()
        .model("M", info("M", "1", &class("T")))
        .library("Lib", "library Lib\nusing M\ndefine N: null as M.T");
    let cache = Cache::default();
    for _ in 0..3 {
        let compilation = run(
            &sources,
            &cache,
            "using M version '1'\ninclude Lib\ndefine function F(t M.T): 1\ndefine A: F(Lib.N)",
        );
        // The included Library's `M.T` is this one's.
        assert!(
            compilation.diagnostics.is_empty(),
            "{:#?}",
            compilation.diagnostics
        );
    }
    // Once for each request: versioned, and not.
    assert_eq!(sources.requests.borrow().len(), 2);
}

#[test]
fn a_host_that_answers_every_name_is_stopped() {
    struct Endless;
    impl Resolver for Endless {
        fn model_info(&self, request: &ModelInfoRequest<'_>) -> Option<Source> {
            let next = format!("{}x", request.name);
            let xml = info(request.name, "1", &requires(&next, "1"));
            Some(Source::new(request.name, xml))
        }

        fn library(&self, _request: &LibraryRequest<'_>) -> Option<Source> {
            None
        }
    }
    let source = Source::new("Test.cql", "library Test\nusing M");
    let compilation = compile(&source, &Endless, &Cache::default());
    assert_eq!(compilation.diagnostics[0].code, Code::ModelInfoMalformed);
}

/// Damages a Model Info at every byte, every way a byte can go wrong that keeps it UTF-8: cut
/// there, the byte deleted, replaced, or its tag repeated. None may panic, and each compiles or
/// is an error at the `using`, or in what the Library then reads.
#[test]
fn damaged_model_infos_never_panic() {
    let xml = info(
        "M",
        "1",
        "<requiredModelInfo name=\"N\" version=\"1\"/>\
         <typeInfo xsi:type=\"SimpleTypeInfo\" name=\"S\" baseType=\"System.String\"/>\
         <typeInfo xsi:type=\"ClassInfo\" name=\"T\" label=\"é\" baseType=\"N.B\">\
         <element name=\"a\" elementType=\"List&lt;M.S&gt;\"/>\
         <element name=\"b\"><elementTypeSpecifier xsi:type=\"TupleTypeSpecifier\">\
         <element name=\"x\"><elementType xsi:type=\"NamedTypeSpecifier\" name=\"S\"/></element>\
         </elementTypeSpecifier></element>\
         <element name=\"c\"><elementTypeSpecifier xsi:type=\"ChoiceTypeSpecifier\">\
         <choice xsi:type=\"IntervalTypeSpecifier\" pointType=\"System.Date\"/>\
         </elementTypeSpecifier></element></typeInfo>",
    );
    let text = "using M\ndefine function F(t M.T): Tuple { a: t.a, b: t.b }\n\
                define function G(s M.S): s as System.String";
    let check = |damaged: String| {
        let sources = Sources::default()
            .model("M", damaged)
            .model("N", info("N", "1", &class("B")));
        let compilation = run(&sources, &Cache::default(), text);
        assert!(
            compilation
                .diagnostics
                .iter()
                .all(|d| d.code != Code::Internal)
        );
    };
    check(xml.clone());
    for (at, _) in xml.char_indices() {
        let (before, after) = xml.split_at(at);
        let mut rest = after.chars();
        rest.next();
        let rest = rest.as_str();
        check(before.to_owned());
        check(format!("{before}{rest}"));
        for replacement in ['<', '"', ':', '\0'] {
            check(format!("{before}{replacement}{rest}"));
        }
        check(format!("{before}{after}{after}"));
    }
}

/// A deep document, which must not overflow a small stack.
#[test]
fn a_deeply_nested_model_info_does_not_overflow() {
    let mut xml = String::new();
    for _ in 0..200_000 {
        let _ = write!(xml, "<a>");
    }
    let thread = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            let closed = format!("{xml}{}", "</a>".repeat(200_000));
            for xml in [xml, closed] {
                let sources = Sources::default().model("M", xml);
                let compilation = run(&sources, &Cache::default(), "using M");
                assert_eq!(compilation.diagnostics[0].code, Code::ModelInfoMalformed);
            }
        });
    thread.unwrap().join().unwrap();
}

/// A request for `name`, with `namespace`, the URL of a `requiredModelInfo`, and `version`.
fn model_request(
    name: &str,
    namespace: Option<&str>,
    url: Option<&str>,
    version: Option<&str>,
) -> Request {
    let owned = |text: Option<&str>| text.map(str::to_owned);
    (
        name.to_owned(),
        owned(namespace),
        owned(url),
        owned(version),
    )
}

/// A cache for CQL 2.0 compiles.
fn v2() -> Cache {
    let mut options = Options::default();
    options.language_version = LanguageVersion::V2_0;
    Cache::new(options)
}

/// Compiles `text` as CQL 2.0 and checks that it gets exactly one Diagnostic, an error with
/// `code` on `at`, labelled in `labels`.
#[track_caller]
fn rejects_v2(sources: &Sources, text: &str, code: Code, at: &str, labels: &[&str]) {
    assert_rejection(&run(sources, &v2(), text), text, code, at, labels);
}

/// Checks that `compilation` succeeded without a Diagnostic.
#[track_caller]
fn accepts(compilation: &Compilation) {
    assert!(
        compilation.diagnostics.is_empty(),
        "{:#?}",
        compilation.diagnostics
    );
    assert!(compilation.elm.is_some());
}

#[test]
fn a_qualified_using_asks_for_the_model_in_its_namespace() {
    let sources = Sources::default()
        .model("ns.M", info("M", "1", &class("T")))
        .model(
            "M",
            info("M", "1", &format!("{}{}", class("T"), class("Other"))),
        );
    accepts(&run(
        &sources,
        &v2(),
        "using ns.M version '1'\ndefine A: null as M.T",
    ));
    // The namespaced model, not the one with only the same name, was loaded.
    rejects_v2(
        &sources,
        "using ns.M\ndefine A: null as M.Other",
        Code::UnresolvedName,
        "M.Other",
        &[],
    );
    assert_eq!(
        sources.requests.borrow()[0],
        model_request("M", Some("ns"), None, Some("1"))
    );
}

#[test]
fn an_aliased_using_asks_for_the_actual_model_name() {
    let sources = Sources::default().model("M", info("M", "1", &class("T")));
    let compilation = run(
        &sources,
        &v2(),
        "using M version '1' called X\ndefine A: null as X.T",
    );
    accepts(&compilation);
    assert_eq!(
        *sources.requests.borrow(),
        [model_request("M", None, None, Some("1"))]
    );
}

#[test]
fn a_qualified_and_aliased_using_asks_for_the_actual_name_and_namespace() {
    let sources = Sources::default()
        .model(
            "ns.M",
            info("M", "1", &format!("{}{}", class("T"), requires("N", "2"))),
        )
        .model("N-2", info("N", "2", &class("U")));
    let compilation = run(
        &sources,
        &v2(),
        "using ns.M version '1' called X\nusing N version '2'\ndefine A: null as X.T\n\
         define B: null as N.U",
    );
    accepts(&compilation);
    // A `requiredModelInfo` asks by name, URL and version, never by the namespace of the `using`
    // that led to it, so `using N version '2'` is the same request and is answered from the cache.
    assert_eq!(
        *sources.requests.borrow(),
        [
            model_request("M", Some("ns"), None, Some("1")),
            model_request("N", None, None, Some("2")),
        ]
    );
}

#[test]
fn a_required_model_is_asked_for_by_its_url() {
    let required = "<requiredModelInfo name=\"N\" url=\"urn:N\" version=\"2\"/>";
    let sources = Sources::default()
        .model("ns.M", info("M", "1", required))
        .model("N", info("N", "2", ""));
    accepts(&run(&sources, &v2(), "using ns.M called X"));
    assert_eq!(
        *sources.requests.borrow(),
        [
            model_request("M", Some("ns"), None, None),
            model_request("N", None, Some("urn:N"), Some("2")),
        ]
    );
}

#[test]
fn each_namespace_is_its_own_cached_request() {
    let sources = Sources::default()
        .model("ns.M", info("M", "1", &class("T")))
        .model("M", info("M", "1", &class("T")))
        .library(
            "Lib",
            "library Lib\nusing ns.M version '1' called X\ndefine public N: null as X.T",
        );
    let cache = v2();
    for _ in 0..3 {
        // Both requests find the model with one identity, so its types are one, and one in use.
        accepts(&run(
            &sources,
            &cache,
            "using M\ninclude Lib\ndefine function F(t M.T): 1\ndefine A: F(Lib.N)",
        ));
    }
    // Once for each request: by namespace, and not.
    assert_eq!(
        *sources.requests.borrow(),
        [
            model_request("M", None, None, None),
            model_request("M", Some("ns"), None, Some("1")),
        ]
    );
}

#[test]
fn aliases_distinguish_models_with_the_same_name_in_different_namespaces() {
    let sources = Sources::default()
        .model("a.M", info("M", "1", &class("T")))
        .model(
            "b.M",
            info("M", "1", &class("T")).replace("urn:M", "urn:other"),
        )
        .library(
            "Lib",
            "library Lib\nusing b.M called B\ndefine Value: null as B.T",
        );
    let text = "using a.M called A\nusing b.M called B\nparameter X A.T\nparameter Y B.T";
    let cache = v2();
    let compilation = run(&sources, &cache, text);
    accepts(&compilation);
    let json: serde_json::Value =
        serde_json::from_str(&to_json(compilation.elm.as_ref().unwrap())).unwrap();
    let parameters = &json["library"]["parameters"]["def"];
    assert_eq!(parameters[0]["parameterTypeSpecifier"]["name"], "{urn:M}T");
    assert_eq!(
        parameters[1]["parameterTypeSpecifier"]["name"],
        "{urn:other}T"
    );
    for _ in 0..2 {
        accepts(&run(
            &sources,
            &cache,
            "using a.M called A\ninclude Lib\ndefine X: Lib.Value",
        ));
    }
}

#[test]
fn version_conflicts_survive_cached_includes_and_changes_of_model_url() {
    let sources = Sources::default()
        .model("ns.M-1", info("M", "1", ""))
        .model("ns.M-2", info("M", "2", "").replace("urn:M", "urn:other"))
        .library("Lib", "library Lib\nusing ns.M version '2' called B");
    let cache = v2();
    accepts(&run(&sources, &cache, "include Lib"));
    let compilation = run(
        &sources,
        &cache,
        "using ns.M version '1' called A\ninclude Lib",
    );
    assert!(compilation.elm.is_none());
    assert_eq!(codes(&compilation), [Code::ModelVersionConflict]);
}

#[test]
fn a_missing_qualified_model_is_reported_by_its_qualified_name() {
    rejects_v2(
        &Sources::default().model("M", info("M", "1", "")),
        "using ns.M version '1' called X\ndefine A: null as X.T",
        Code::ModelNotFound,
        "using ns.M version '1' called X",
        &[],
    );
    let compilation = run(&Sources::default(), &v2(), "using ns.M called X");
    let message = &compilation.diagnostics[0].message;
    assert!(message.contains("`ns.M`"), "{message}");
    // System is built in, and in no namespace.
    rejects_v2(
        &Sources::default(),
        "using ns.System called S",
        Code::ModelNotFound,
        "using ns.System called S",
        &[],
    );
}

#[test]
fn a_qualified_model_must_match_its_name_and_version() {
    let sources = Sources::default()
        .model("ns.M", info("M", "1", &class("T")))
        .model("ns.N", info("M", "1", ""));
    let using = "using ns.M version '2' called X";
    rejects_v2(
        &sources,
        using,
        Code::ModelVersionMismatch,
        using,
        &["ns.M.xml"],
    );
    let message = &run(&sources, &v2(), using).diagnostics[0].message;
    assert!(message.contains("`ns.M` version '2'"), "{message}");
    rejects_v2(
        &sources,
        "using ns.N called X",
        Code::ModelNameMismatch,
        "using ns.N called X",
        &["ns.N.xml"],
    );
}

#[test]
fn a_cql_1_5_using_asks_without_a_namespace() {
    let sources = Sources::default().model("M", info("M", "1", &class("T")));
    accepts(&run(
        &sources,
        &Cache::default(),
        "using M version '1'\ndefine A: null as M.T",
    ));
    assert_eq!(
        *sources.requests.borrow(),
        [model_request("M", None, None, Some("1"))]
    );
}
