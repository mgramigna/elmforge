//! Equivalent terminology membership (`~in` / `~contains`) against `ValueSets` and `CodeSystems`
//! is a CQL 2.0 feature (ADR 0010).
//! - `x ~in T` lowers to `InValueSet` / `AnyInValueSet` / `InCodeSystem` / `AnyInCodeSystem`
//!   (spec: 09-b-cqlreference#equivalentin-valueset, #equivalentin-codesystem).
//! - `T ~contains x` lowers to `ValueSetContains` / `ValueSetContainsAny` / `CodeSystemContains` /
//!   `CodeSystemContainsAny`
//!   (spec: 09-b-cqlreference#equivalentcontains-valueset, #equivalentcontains-codesystem,
//!   04-logicalspecification#valuesetcontains, #valuesetcontainsany,
//!   #codesystemcontains, #codesystemcontainsany).
#![cfg(test)]

use elmforge::{
    Cache, Code, Compilation, EmptyResolver, LanguageVersion, LibraryRequest, ModelInfoRequest,
    Options, Resolver, Source, compile, to_json,
};
use serde_json::{Value, json};

const BOOLEAN: &str = "{urn:hl7-org:elm-types:r1}Boolean";
const CODE: &str = "{urn:hl7-org:elm-types:r1}Code";
const CODE_SYSTEM: &str = "{urn:hl7-org:elm-types:r1}CodeSystem";
const CONCEPT: &str = "{urn:hl7-org:elm-types:r1}Concept";
const STRING: &str = "{urn:hl7-org:elm-types:r1}String";
const VALUE_SET: &str = "{urn:hl7-org:elm-types:r1}ValueSet";

/// Declarations shared across tests; URIs are intentionally unreachable to guarantee static-only
/// compilation with no external terminology lookup.
const HEADER: &str = "\
library Test
codesystem \"CS\": 'http://example.invalid/codesystem/cs'
valueset \"VS\": 'http://example.invalid/valueset/vs'
code \"C\": '12345678' from \"CS\"
concept \"Con\": { \"C\" }
parameter \"PVS\" ValueSet
parameter \"PCS\" CodeSystem
define \"VSE\": \"VS\"
define \"CSE\": \"CS\"
";

fn options(version: LanguageVersion) -> Options {
    let mut options = Options::default();
    options.language_version = version;
    options
}

fn compile_with(options: Options, text: &str) -> Compilation {
    compile(
        &Source::new("Test.cql", text),
        &EmptyResolver,
        &Cache::new(options),
    )
}

fn compile_in(version: LanguageVersion, text: &str) -> Compilation {
    compile_with(options(version), text)
}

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

fn expressions(compilation: &Compilation) -> Vec<Value> {
    clean(compilation)
        .into_iter()
        .map(|def| def["expression"].clone())
        .collect()
}

fn sig_named(name: &str) -> Value {
    json!({ "type": "NamedTypeSpecifier", "name": name })
}

fn sig_list(element: &str) -> Value {
    json!({
        "type": "ListTypeSpecifier",
        "elementType": { "type": "NamedTypeSpecifier", "name": element }
    })
}

/// Strips incidental metadata from a signature entry so tests check type specifiers directly.
fn strip_sig_meta(entry: &Value) -> Value {
    match entry["type"].as_str() {
        Some("NamedTypeSpecifier") => sig_named(entry["name"].as_str().unwrap()),
        Some("ListTypeSpecifier") => json!({
            "type": "ListTypeSpecifier",
            "elementType": strip_sig_meta(&entry["elementType"])
        }),
        _ => entry.clone(),
    }
}

fn signature(node: &Value) -> Vec<Value> {
    node["signature"]
        .as_array()
        .unwrap()
        .iter()
        .map(strip_sig_meta)
        .collect()
}

fn assert_named_overloads(
    exprs: &[Value],
    vs_single: &str,
    vs_any: &str,
    cs_single: &str,
    cs_any: &str,
) {
    let overloads = [
        (false, "code", "Literal", sig_named(STRING)),
        (false, "code", "CodeRef", sig_named(CODE)),
        (false, "code", "ConceptRef", sig_named(CONCEPT)),
        (true, "codes", "List", sig_list(STRING)),
        (true, "codes", "List", sig_list(CODE)),
        (true, "codes", "List", sig_list(CONCEPT)),
    ];
    let terminologies = [
        (vs_single, vs_any, "valueset", "valuesetExpression", "VS"),
        (
            cs_single,
            cs_any,
            "codesystem",
            "codesystemExpression",
            "CS",
        ),
    ];
    let mut index = 0;
    for (single_kind, any_kind, term_field, expr_field, term_name) in terminologies {
        for (is_list, code_field, code_type, expected_sig) in &overloads {
            let expr = &exprs[index];
            index += 1;
            let kind = if *is_list { any_kind } else { single_kind };
            assert_eq!(expr["type"], kind, "{expr}");
            assert_eq!(expr["resultTypeName"], BOOLEAN, "{expr}");
            assert_eq!(expr[code_field]["type"], *code_type, "{expr}");
            assert_eq!(expr[term_field]["name"], term_name, "{expr}");
            if term_field == "valueset" {
                assert_eq!(expr[term_field]["preserve"], true, "{expr}");
            }
            assert!(expr.get(expr_field).is_none(), "{expr}");
            assert_eq!(
                signature(expr),
                std::slice::from_ref(expected_sig),
                "{expr}"
            );
        }
    }
    assert_eq!(index, exprs.len());
}

#[test]
fn equivalent_in_value_set_and_code_system_overloads() {
    let text = format!(
        "{HEADER}\
         define VsString: '12345678' ~in \"VS\"\n\
         define VsCode: \"C\" ~in \"VS\"\n\
         define VsConcept: \"Con\" ~in \"VS\"\n\
         define VsListString: {{ '12345678' }} ~in \"VS\"\n\
         define VsListCode: {{ \"C\" }} ~in \"VS\"\n\
         define VsListConcept: {{ \"Con\" }} ~in \"VS\"\n\
         define CsString: '12345678' ~in \"CS\"\n\
         define CsCode: \"C\" ~in \"CS\"\n\
         define CsConcept: \"Con\" ~in \"CS\"\n\
         define CsListString: {{ '12345678' }} ~in \"CS\"\n\
         define CsListCode: {{ \"C\" }} ~in \"CS\"\n\
         define CsListConcept: {{ \"Con\" }} ~in \"CS\"\n"
    );
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, &text));
    // Skip VSE and CSE from HEADER.
    assert_named_overloads(
        &exprs[2..],
        "InValueSet",
        "AnyInValueSet",
        "InCodeSystem",
        "AnyInCodeSystem",
    );
}

#[test]
fn equivalent_contains_value_set_and_code_system_overloads() {
    let text = format!(
        "{HEADER}\
         define VsString: \"VS\" ~contains '12345678'\n\
         define VsCode: \"VS\" ~contains \"C\"\n\
         define VsConcept: \"VS\" ~contains \"Con\"\n\
         define VsListString: \"VS\" ~contains {{ '12345678' }}\n\
         define VsListCode: \"VS\" ~contains {{ \"C\" }}\n\
         define VsListConcept: \"VS\" ~contains {{ \"Con\" }}\n\
         define CsString: \"CS\" ~contains '12345678'\n\
         define CsCode: \"CS\" ~contains \"C\"\n\
         define CsConcept: \"CS\" ~contains \"Con\"\n\
         define CsListString: \"CS\" ~contains {{ '12345678' }}\n\
         define CsListCode: \"CS\" ~contains {{ \"C\" }}\n\
         define CsListConcept: \"CS\" ~contains {{ \"Con\" }}\n"
    );
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, &text));
    assert_named_overloads(
        &exprs[2..],
        "ValueSetContains",
        "ValueSetContainsAny",
        "CodeSystemContains",
        "CodeSystemContainsAny",
    );
}

fn assert_dynamic(
    expr: &Value,
    kind: &str,
    code_field: &str,
    value_set: bool,
    expr_type: &str,
    expr_name: Option<&str>,
    expected_sig: &[Value],
) {
    let (ref_field, expr_field) = if value_set {
        ("valueset", "valuesetExpression")
    } else {
        ("codesystem", "codesystemExpression")
    };
    assert_eq!(expr["type"], kind, "{expr}");
    assert_eq!(expr["resultTypeName"], BOOLEAN, "{expr}");
    assert!(expr.get(code_field).is_some(), "{expr}");
    assert!(expr.get(ref_field).is_none(), "{expr}");
    assert_eq!(expr[expr_field]["type"], expr_type, "{expr}");
    if let Some(name) = expr_name {
        assert_eq!(expr[expr_field]["name"], name, "{expr}");
    }
    assert_eq!(signature(expr), expected_sig, "{expr}");
}

#[test]
fn dynamic_terminology_in_stays_expression_with_full_signature() {
    let text = format!(
        "{HEADER}\
         define InVse: \"C\" ~in \"VSE\"\n\
         define AnyInPvs: {{ \"C\" }} ~in \"PVS\"\n\
         define InCse: \"C\" ~in \"CSE\"\n\
         define AnyInPcs: {{ \"C\" }} ~in \"PCS\"\n\
         define CondCsIn: '1' ~in (if true then \"CS\" else \"CS\")\n"
    );
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, &text));
    let (vs, cs) = (sig_named(VALUE_SET), sig_named(CODE_SYSTEM));
    let (code, codes, str_ty) = (sig_named(CODE), sig_list(CODE), sig_named(STRING));
    assert_dynamic(
        &exprs[2],
        "InValueSet",
        "code",
        true,
        "ExpressionRef",
        Some("VSE"),
        &[code.clone(), vs.clone()],
    );
    assert_dynamic(
        &exprs[3],
        "AnyInValueSet",
        "codes",
        true,
        "ParameterRef",
        Some("PVS"),
        &[codes.clone(), vs],
    );
    assert_dynamic(
        &exprs[4],
        "InCodeSystem",
        "code",
        false,
        "ExpressionRef",
        Some("CSE"),
        &[code, cs.clone()],
    );
    assert_dynamic(
        &exprs[5],
        "AnyInCodeSystem",
        "codes",
        false,
        "ParameterRef",
        Some("PCS"),
        &[codes, cs.clone()],
    );
    assert_dynamic(
        &exprs[6],
        "InCodeSystem",
        "code",
        false,
        "If",
        None,
        &[str_ty, cs],
    );
}

#[test]
fn dynamic_terminology_contains_stays_expression_with_full_signature() {
    let text = format!(
        "{HEADER}\
         define VseContains: \"VSE\" ~contains \"C\"\n\
         define PvsContainsAny: \"PVS\" ~contains {{ \"C\" }}\n\
         define CseContains: \"CSE\" ~contains \"C\"\n\
         define PcsContainsAny: \"PCS\" ~contains {{ \"C\" }}\n\
         define CondVsContains: (if true then \"VS\" else \"VS\") ~contains '1'\n"
    );
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, &text));
    let (vs, cs) = (sig_named(VALUE_SET), sig_named(CODE_SYSTEM));
    let (code, codes, str_ty) = (sig_named(CODE), sig_list(CODE), sig_named(STRING));
    assert_dynamic(
        &exprs[2],
        "ValueSetContains",
        "code",
        true,
        "ExpressionRef",
        Some("VSE"),
        &[vs.clone(), code.clone()],
    );
    assert_dynamic(
        &exprs[3],
        "ValueSetContainsAny",
        "codes",
        true,
        "ParameterRef",
        Some("PVS"),
        &[vs.clone(), codes.clone()],
    );
    assert_dynamic(
        &exprs[4],
        "CodeSystemContains",
        "code",
        false,
        "ExpressionRef",
        Some("CSE"),
        &[cs.clone(), code],
    );
    assert_dynamic(
        &exprs[5],
        "CodeSystemContainsAny",
        "codes",
        false,
        "ParameterRef",
        Some("PCS"),
        &[cs, codes],
    );
    assert_dynamic(
        &exprs[6],
        "ValueSetContains",
        "code",
        true,
        "If",
        None,
        &[vs, str_ty],
    );
}

#[derive(Debug)]
struct Libraries(&'static [(&'static str, &'static str)]);

impl Resolver for Libraries {
    fn model_info(&self, _request: &ModelInfoRequest<'_>) -> Option<Source> {
        None
    }

    fn library(&self, request: &LibraryRequest<'_>) -> Option<Source> {
        let (name, text) = self.0.iter().find(|(name, _)| *name == request.name)?;
        Some(Source::new(format!("{name}.cql"), *text))
    }
}

#[test]
fn included_library_terminology_keeps_library_ref_and_single_signature() {
    let libraries = Libraries(&[(
        "Terms",
        "library Terms\n\
         codesystem \"CS\": 'http://example.invalid/cs'\n\
         valueset \"VS\": 'http://example.invalid/vs'\n",
    )]);
    let text = "library Root\ninclude Terms called T\n\
                define A: '1' ~in T.\"VS\"\n\
                define B: T.\"VS\" ~contains '1'\n\
                define C: { '1' } ~in T.\"CS\"\n\
                define D: T.\"CS\" ~contains { '1' }\n";
    let compilation = compile(
        &Source::new("Root.cql", text),
        &libraries,
        &Cache::new(options(LanguageVersion::V2_0)),
    );
    let exprs = expressions(&compilation);
    let expected = [
        ("InValueSet", "valueset", "VS", sig_named(STRING)),
        ("ValueSetContains", "valueset", "VS", sig_named(STRING)),
        ("AnyInCodeSystem", "codesystem", "CS", sig_list(STRING)),
        (
            "CodeSystemContainsAny",
            "codesystem",
            "CS",
            sig_list(STRING),
        ),
    ];
    for (expr, (kind, ref_field, name, expected_sig)) in exprs.iter().zip(expected) {
        assert_eq!(expr["type"], kind, "{expr}");
        assert_eq!(expr[ref_field]["libraryName"], "T", "{expr}");
        assert_eq!(expr[ref_field]["name"], name, "{expr}");
        assert_eq!(signature(expr), vec![expected_sig], "{expr}");
    }
}

#[test]
fn null_and_list_conversions_match_legacy_terminology_membership() {
    let text = format!(
        "{HEADER}\
         define NullInVs: null ~in \"VS\"\n\
         define VsContainsNull: \"VS\" ~contains null\n\
         define NullInCs: null ~in \"CS\"\n\
         define CsContainsNull: \"CS\" ~contains null\n\
         define NullAsStrInVs: (null as String) ~in \"VS\"\n\
         define VsContainsNullAsStr: \"VS\" ~contains (null as String)\n\
         define NullAsCodeInVs: (null as Code) ~in \"VS\"\n\
         define VsContainsNullAsCode: \"VS\" ~contains (null as Code)\n\
         define NullAsConceptInCs: (null as Concept) ~in \"CS\"\n\
         define CsContainsNullAsConcept: \"CS\" ~contains (null as Concept)\n\
         define EmptyInVs: {{}} ~in \"VS\"\n\
         define VsContainsEmpty: \"VS\" ~contains {{}}\n\
         define MixedInVs: {{ \"C\", \"Con\" }} ~in \"VS\"\n\
         define VsContainsMixed: \"VS\" ~contains {{ \"C\", \"Con\" }}\n"
    );
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, &text));

    // Bare `null` selects the String overload with an implicit `As` to String.
    for (expr, kind) in exprs[2..6].iter().zip([
        "InValueSet",
        "ValueSetContains",
        "InCodeSystem",
        "CodeSystemContains",
    ]) {
        assert_eq!(expr["type"], kind, "{expr}");
        assert_eq!(expr["code"]["type"], "As", "{expr}");
        assert_eq!(expr["code"]["asType"], STRING, "{expr}");
        assert_eq!(expr["code"]["operand"]["type"], "Null", "{expr}");
        assert_eq!(signature(expr), vec![sig_named(STRING)], "{expr}");
    }

    // Explicit `null as T` selects the T overload directly without wrapping a second `As`.
    for (expr, (kind, ty)) in exprs[6..12].iter().zip([
        ("InValueSet", STRING),
        ("ValueSetContains", STRING),
        ("InValueSet", CODE),
        ("ValueSetContains", CODE),
        ("InCodeSystem", CONCEPT),
        ("CodeSystemContains", CONCEPT),
    ]) {
        assert_eq!(expr["type"], kind, "{expr}");
        assert_eq!(expr["code"]["type"], "As", "{expr}");
        assert_eq!(expr["code"]["asTypeSpecifier"]["name"], ty, "{expr}");
        assert_eq!(expr["code"]["resultTypeName"], ty, "{expr}");
        assert_eq!(expr["code"]["operand"]["type"], "Null", "{expr}");
        assert_eq!(signature(expr), vec![sig_named(ty)], "{expr}");
    }

    // Empty list `{}` selects the `List<String>` any-member form.
    for (expr, kind) in exprs[12..14]
        .iter()
        .zip(["AnyInValueSet", "ValueSetContainsAny"])
    {
        assert_eq!(expr["type"], kind, "{expr}");
        assert_eq!(signature(expr), vec![sig_list(STRING)], "{expr}");
    }

    // Mixed `{ Code, Concept }` promotes the Code element via `ToConcept` and picks `List<Concept>`.
    for (expr, kind) in exprs[14..16]
        .iter()
        .zip(["AnyInValueSet", "ValueSetContainsAny"])
    {
        assert_eq!(expr["type"], kind, "{expr}");
        assert_eq!(expr["codes"]["type"], "List", "{expr}");
        assert_eq!(expr["codes"]["element"][0]["type"], "ToConcept", "{expr}");
        assert_eq!(expr["codes"]["element"][1]["type"], "ConceptRef", "{expr}");
        assert_eq!(signature(expr), vec![sig_list(CONCEPT)], "{expr}");
    }
}

#[test]
fn list_equivalent_membership_stays_distinct_from_terminology_membership() {
    let text = format!(
        "{HEADER}\
         define ListInCode: \"C\" ~in {{ \"C\" }}\n\
         define ListContainsCode: {{ \"C\" }} ~contains \"C\"\n\
         define ListInVs: \"VS\" ~in {{ \"VS\" }}\n\
         define ListContainsVs: {{ \"VS\" }} ~contains \"VS\"\n\
         define TermInVs: \"C\" ~in \"VS\"\n\
         define TermContainsVs: \"VS\" ~contains \"C\"\n"
    );
    let exprs = expressions(&compile_in(LanguageVersion::V2_0, &text));
    assert_eq!(exprs[2]["type"], "EquivalentIn");
    assert_eq!(exprs[3]["type"], "EquivalentContains");
    assert_eq!(exprs[4]["type"], "EquivalentIn");
    assert_eq!(exprs[5]["type"], "EquivalentContains");
    assert_eq!(exprs[6]["type"], "InValueSet");
    assert_eq!(exprs[7]["type"], "ValueSetContains");
}

#[test]
fn invalid_terminology_membership_pairs_and_precision_report_diagnostics() {
    let invalid_pairs = [
        "5 ~in \"VS\"",
        "\"VS\" ~contains 5",
        "5 ~in \"CS\"",
        "\"CS\" ~contains 5",
        "{ 1, 2 } ~in \"VS\"",
        "\"VS\" ~contains { 1, 2 }",
        "{ 1, 2 } ~in \"CS\"",
        "\"CS\" ~contains { 1, 2 }",
        "\"C\" ~contains \"VS\"",
        "\"VS\" ~in \"C\"",
        "\"C\" ~contains \"CS\"",
        "\"CS\" ~in \"C\"",
        "\"VS\" ~contains \"CS\"",
        "\"CS\" ~contains \"VS\"",
        "\"VS\" ~in \"CS\"",
        "\"CS\" ~in \"VS\"",
        "\"VS\" contains \"C\"",
        "\"CS\" contains \"C\"",
    ];
    for expr in invalid_pairs {
        let text = format!("{HEADER}define A: {expr}\n");
        let compilation = compile_in(LanguageVersion::V2_0, &text);
        let (start, end) = at(&text, expr, 0);
        assert!(compilation.elm.is_none(), "{expr}");
        assert_eq!(
            found(&compilation),
            [(Code::NoMatchingOverload, start, end)],
            "{expr}: {:?}",
            compilation.diagnostics
        );
    }

    let with_precision = [
        ("'1' ~in day of \"VS\"", "day"),
        ("\"VS\" ~contains day of '1'", "day"),
        ("\"C\" ~in year of \"CS\"", "year"),
        ("\"CS\" ~contains year of \"C\"", "year"),
        ("'1' ~in week of \"VS\"", "week"),
        ("\"VS\" ~contains week of '1'", "week"),
    ];
    for (expr, unit) in with_precision {
        let text = format!("{HEADER}define A: {expr}\n");
        let compilation = compile_in(LanguageVersion::V2_0, &text);
        let (start, end) = at(&text, unit, 0);
        assert!(compilation.elm.is_none(), "{expr}");
        assert_eq!(
            found(&compilation),
            [(Code::TypeMismatch, start, end)],
            "{expr}: {:?}",
            compilation.diagnostics
        );
    }
}

#[test]
fn equivalent_terminology_membership_is_gated_in_one_point_five() {
    let cases = [
        ("\"C\" ~in \"VS\"", "~in"),
        ("\"VS\" ~contains \"C\"", "~contains"),
        ("'1' ~in \"VS\"", "~in"),
        ("\"VS\" ~contains '1'", "~contains"),
        ("{ \"C\" } ~in \"VS\"", "~in"),
        ("\"VS\" ~contains { \"C\" }", "~contains"),
        ("\"C\" ~in \"CS\"", "~in"),
        ("\"CS\" ~contains \"C\"", "~contains"),
        ("\"VSE\" ~contains \"C\"", "~contains"),
        ("\"PVS\" ~contains \"C\"", "~contains"),
        (
            "\"VS\" ~contains Code { code: '1', system: 'http://example.invalid/cs' }",
            "~contains",
        ),
        ("\"VS\" ~contains null", "~contains"),
    ];
    for (expr, op) in cases {
        let text = format!("{HEADER}define A: {expr}\n");
        let compilation = compile_in(LanguageVersion::V1_5, &text);
        let (start, end) = at(&text, op, 0);
        assert!(compilation.elm.is_none(), "{expr}");
        assert_eq!(
            found(&compilation),
            [(Code::LanguageVersionRequired, start, end)],
            "{expr}: {:?}",
            compilation.diagnostics
        );
    }
}

#[test]
fn legacy_terminology_membership_is_preserved_identically_across_versions() {
    let text = format!(
        "{HEADER}\
         define L1: \"C\" in \"VS\"\n\
         define L2: {{ \"C\" }} in \"VS\"\n\
         define L3: '12345678' in \"CS\"\n\
         define L4: {{ '12345678' }} in \"CS\"\n\
         define L5: \"C\" in \"VSE\"\n\
         define L6: null in \"VS\"\n\
         define L7: \"Con\" in \"VS\"\n"
    );
    let old = compile_in(LanguageVersion::V1_5, &text);
    let new = compile_in(LanguageVersion::V2_0, &text);
    assert!(old.diagnostics.is_empty(), "{:?}", old.diagnostics);
    assert!(new.diagnostics.is_empty(), "{:?}", new.diagnostics);
    let old_json = to_json(old.elm.as_ref().unwrap());
    let new_json = to_json(new.elm.as_ref().unwrap());
    assert_eq!(old_json, new_json);

    let exprs = expressions(&new);
    assert_eq!(exprs[2]["type"], "InValueSet");
    assert_eq!(exprs[3]["type"], "AnyInValueSet");
    assert_eq!(exprs[4]["type"], "InCodeSystem");
    assert_eq!(exprs[5]["type"], "AnyInCodeSystem");
    assert_eq!(exprs[6]["type"], "InValueSet");
    assert_eq!(exprs[6]["valuesetExpression"]["type"], "ExpressionRef");
    assert_eq!(exprs[7]["type"], "InValueSet");
    assert_eq!(exprs[7]["code"]["type"], "As");
    assert_eq!(exprs[8]["type"], "InValueSet");
}

#[test]
fn terminology_contains_nodes_strip_all_optional_metadata() {
    let text = format!(
        "{HEADER}\
         define S1: \"VS\" ~contains \"C\"\n\
         define S2: \"VSE\" ~contains {{ \"C\" }}\n\
         define S3: \"CS\" ~contains '1'\n\
         define S4: \"PCS\" ~contains {{ '1' }}\n"
    );
    let mut bare = options(LanguageVersion::V2_0);
    bare.local_ids = false;
    bare.locators = false;
    bare.result_types = false;
    bare.signatures = false;
    bare.narrative = false;
    let exprs = expressions(&compile_with(bare, &text));
    for (expr, (kind, ref_field, expr_field, code_field)) in exprs[2..].iter().zip([
        ("ValueSetContains", Some("valueset"), None, "code"),
        (
            "ValueSetContainsAny",
            None,
            Some("valuesetExpression"),
            "codes",
        ),
        ("CodeSystemContains", Some("codesystem"), None, "code"),
        (
            "CodeSystemContainsAny",
            None,
            Some("codesystemExpression"),
            "codes",
        ),
    ]) {
        assert_eq!(expr["type"], kind, "{expr}");
        assert!(expr.get("localId").is_none(), "{expr}");
        assert!(expr.get("locator").is_none(), "{expr}");
        assert!(expr.get("resultTypeName").is_none(), "{expr}");
        assert_eq!(expr["signature"], json!([]), "{expr}");
        assert!(expr[code_field].get("localId").is_none(), "{expr}");
        assert!(expr[code_field].get("locator").is_none(), "{expr}");
        if let Some(field) = ref_field {
            assert!(expr[field].get("localId").is_none(), "{expr}");
            assert!(expr[field].get("locator").is_none(), "{expr}");
            assert!(expr[field].get("resultTypeName").is_none(), "{expr}");
        }
        if let Some(field) = expr_field {
            assert!(expr[field].get("localId").is_none(), "{expr}");
            assert!(expr[field].get("locator").is_none(), "{expr}");
            assert!(expr[field].get("resultTypeName").is_none(), "{expr}");
        }
    }
}
