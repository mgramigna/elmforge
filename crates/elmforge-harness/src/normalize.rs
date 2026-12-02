//! Normalization and comparison of ELM JSON for Differential Tests (ADR 0006).
//!
//! Both sides go through [`normalize`]; [`compare`] then applies the one asymmetric rule, that
//! Elmforge may carry metadata the Oracle lacks. The rules, from the resolution of issue #12:
//!
//! 1. Status is compared first, by the caller; ELM is compared only when both sides accept.
//! 2. Key order is ignored. Array order is kept, except `statements.def`, matched by key.
//! 3. `CqlToElmInfo` and `CqlToElmError` annotations, `localId`, and narrative (`Annotation.s`)
//!    are stripped, and so is any annotation entry left empty. `locator` is kept only on
//!    `statements.def` entries.
//! 4. Wherever the Oracle has a result type, Elmforge must have an equal one; Elmforge's extra
//!    result types (and locators) are allowed.
//! 5. Numbers are compared by their digit text. Empty arrays must match exactly.

use std::fmt;

use crate::json::Json;

/// Annotation entry types that are translator bookkeeping, not ELM meaning.
const STRIPPED_ANNOTATIONS: &[&str] = &["CqlToElmInfo", "CqlToElmError"];

/// The fields that refer to another node by its `localId`.
const LOCAL_ID_REFERENCES: &[&str] = &["includedIn", "includeFrom"];

/// Fields Elmforge may have where the Oracle has none (ADR 0004's superset).
const TOLERATED_EXTRAS: &[&str] = &["resultTypeName", "resultTypeSpecifier", "locator"];

/// Puts an ELM JSON document into comparable form, in place.
pub fn normalize(document: &mut Json) {
    if document.get("library").is_none() {
        return;
    }
    // Statement locators survive the global strip: take them out first, put them back after.
    let mut saved_locators = Vec::new();
    if let Some(defs) = statements_mut(document) {
        for def in defs.iter_mut() {
            saved_locators.push(match def {
                Json::Object(fields) => take_field(fields, "locator"),
                _ => None,
            });
        }
    }
    strip(document);
    if let Some(defs) = statements_mut(document) {
        for (def, locator) in defs.iter_mut().zip(saved_locators) {
            if let (Json::Object(fields), Some(locator)) = (def, locator) {
                fields.push(("locator".to_owned(), locator));
            }
        }
    }
    // A statement's key renders its operand types, so fields are put in order before it is taken.
    document.sort_keys();
    if let Some(defs) = statements_mut(document) {
        defs.sort_by_cached_key(statement_key);
    }
}

/// The definitions of a document, `library.statements.def`.
pub fn statements_mut(document: &mut Json) -> Option<&mut Vec<Json>> {
    match document
        .get_mut("library")?
        .get_mut("statements")?
        .get_mut("def")?
    {
        Json::Array(defs) => Some(defs),
        _ => None,
    }
}

/// Puts one definition on its own into comparable form, as [`normalize`] does in its Library.
pub fn normalize_statement(statement: Json) -> Json {
    let object = |key: &str, value| Json::Object(vec![(key.to_owned(), value)]);
    let mut document = object(
        "library",
        object("statements", object("def", Json::Array(vec![statement]))),
    );
    normalize(&mut document);
    statements_mut(&mut document)
        .and_then(Vec::pop)
        .unwrap_or(Json::Null)
}

/// Fails if `document` has a `Retrieve` field that refers to a node by `localId`. Neither compiler
/// emits one, and stripping `localId` would leave it dangling (ADR 0006).
pub fn check_no_local_id_references(document: &Json) -> Result<(), String> {
    let mut stack = vec![document];
    while let Some(value) = stack.pop() {
        match value {
            Json::Array(items) => stack.extend(items),
            Json::Object(fields) => {
                for (key, field) in fields {
                    if LOCAL_ID_REFERENCES.contains(&key.as_str()) {
                        return Err(format!(
                            "`{key}` refers to a node by `localId`, which the normalizer strips"
                        ));
                    }
                    stack.push(field);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

fn take_field(fields: &mut Vec<(String, Json)>, key: &str) -> Option<Json> {
    let index = fields.iter().position(|(k, _)| k == key)?;
    Some(fields.remove(index).1)
}

/// Removes `localId`, `locator`, and translator annotations everywhere.
fn strip(document: &mut Json) {
    let mut stack = vec![document];
    while let Some(value) = stack.pop() {
        match value {
            Json::Array(items) => stack.extend(items.iter_mut()),
            Json::Object(fields) => {
                fields.retain(|(key, _)| key != "localId" && key != "locator");
                for (key, field) in fields.iter_mut() {
                    if key == "annotation"
                        && let Json::Array(entries) = field
                    {
                        strip_annotations(entries);
                    }
                }
                stack.extend(fields.iter_mut().map(|(_, v)| v));
            }
            _ => {}
        }
    }
}

fn strip_annotations(entries: &mut Vec<Json>) {
    entries.retain_mut(|entry| {
        let Json::Object(fields) = entry else {
            return true;
        };
        let kind = fields
            .iter()
            .find(|(key, _)| key == "type")
            .and_then(|(_, value)| value.as_str());
        if kind.is_some_and(|kind| STRIPPED_ANNOTATIONS.contains(&kind)) {
            return false;
        }
        if kind == Some("Annotation") {
            fields.retain(|(key, _)| key != "s");
        }
        // Left empty: nothing but its `type` and empty lists.
        !fields.iter().all(|(key, value)| {
            key == "type" || matches!(value, Json::Array(items) if items.is_empty())
        })
    });
}

/// A statement's identity: its name, plus operand types for a function overload.
pub fn statement_key(def: &Json) -> String {
    let name = def.get("name").and_then(Json::as_str).unwrap_or_default();
    match def.get("operand") {
        Some(Json::Array(operands)) => {
            let types: Vec<String> = operands
                .iter()
                .map(|operand| {
                    operand
                        .get("operandTypeSpecifier")
                        .or_else(|| operand.get("operandType"))
                        .map_or_else(|| "?".to_owned(), |t| t.render(usize::MAX))
                })
                .collect();
            format!("{name}({})", types.join(", "))
        }
        _ => name.to_owned(),
    }
}

/// The first difference between two normalized documents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mismatch {
    /// Where, as a JSON path such as `library.usings.def[0].uri`.
    pub path: String,
    /// What the Oracle has there, or `None` if it has nothing.
    pub expected: Option<String>,
    /// What Elmforge has there, or `None` if it has nothing.
    pub actual: Option<String>,
}

impl fmt::Display for Mismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |side: &Option<String>| side.clone().unwrap_or_else(|| "(absent)".to_owned());
        write!(
            f,
            "ELM differs at {}\n  Oracle:   {}\n  Elmforge: {}",
            self.path,
            show(&self.expected),
            show(&self.actual)
        )
    }
}

/// How much of each subtree a [`Mismatch`] shows.
const SNIPPET: usize = 400;

/// Compares normalized documents: the Oracle's (`expected`) and Elmforge's (`actual`).
///
/// Iterative, so deep ELM costs heap rather than stack.
pub fn compare(expected: &Json, actual: &Json) -> Result<(), Mismatch> {
    if let Some(mismatch) = compare_statement_keys(expected, actual) {
        return Err(mismatch);
    }
    let mismatch = |path: &str, e: Option<&Json>, a: Option<&Json>| Mismatch {
        path: path.to_owned(),
        expected: e.map(|e| e.render(SNIPPET)),
        actual: a.map(|a| a.render(SNIPPET)),
    };
    let mut stack = vec![(String::new(), expected, actual)];
    while let Some((path, e, a)) = stack.pop() {
        match (e, a) {
            (Json::Object(e_fields), Json::Object(a_fields)) => {
                for (key, e_value) in e_fields {
                    let child = join(&path, key);
                    match a.get(key) {
                        Some(a_value) => stack.push((child, e_value, a_value)),
                        None => return Err(mismatch(&child, Some(e_value), None)),
                    }
                }
                for (key, a_value) in a_fields {
                    if e.get(key).is_none() && !TOLERATED_EXTRAS.contains(&key.as_str()) {
                        return Err(mismatch(&join(&path, key), None, Some(a_value)));
                    }
                }
            }
            (Json::Array(e_items), Json::Array(a_items)) => {
                if e_items.len() != a_items.len() {
                    return Err(mismatch(&path, Some(e), Some(a)));
                }
                // Push in reverse so the first differing element is reported first.
                for (i, (e_item, a_item)) in e_items.iter().zip(a_items).enumerate().rev() {
                    let child = if path.ends_with("statements.def") {
                        format!("{path}[{:?}]", statement_key(e_item))
                    } else {
                        format!("{path}[{i}]")
                    };
                    stack.push((child, e_item, a_item));
                }
            }
            _ if e == a => {}
            _ => return Err(mismatch(&path, Some(e), Some(a))),
        }
    }
    Ok(())
}

/// Reports a missing or extra statement by name, before any structural difference.
fn compare_statement_keys(expected: &Json, actual: &Json) -> Option<Mismatch> {
    let keys = |document: &Json| -> Vec<String> {
        match document
            .get("library")
            .and_then(|library| library.get("statements"))
            .and_then(|statements| statements.get("def"))
        {
            Some(Json::Array(defs)) => defs.iter().map(statement_key).collect(),
            _ => Vec::new(),
        }
    };
    let (expected_keys, actual_keys) = (keys(expected), keys(actual));
    if expected_keys == actual_keys {
        return None;
    }
    let missing = expected_keys.iter().find(|key| !actual_keys.contains(key));
    let extra = actual_keys.iter().find(|key| !expected_keys.contains(key));
    Some(Mismatch {
        path: "library.statements.def".to_owned(),
        expected: missing.map(|key| format!("statement {key:?}")),
        actual: extra
            .map(|key| format!("statement {key:?}"))
            .or_else(|| Some(format!("statements {actual_keys:?}"))),
    })
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_owned()
    } else {
        format!("{path}.{key}")
    }
}

#[cfg(test)]
mod tests {
    use super::{check_no_local_id_references, compare, normalize};
    use crate::json::{Json, parse};

    fn normalized(text: &str) -> Json {
        let mut value = parse(text).unwrap();
        normalize(&mut value);
        value
    }

    fn check(oracle: &str, elmforge: &str) -> Result<(), String> {
        compare(&normalized(oracle), &normalized(elmforge)).map_err(|m| m.to_string())
    }

    #[test]
    fn strips_translator_bookkeeping_and_ids() {
        let oracle = r#"{"library":{"annotation":[{"type":"CqlToElmInfo","translatorOptions":"x"},
            {"type":"Annotation","s":{"r":"1"},"t":[]}],"localId":"0",
            "identifier":{"id":"A"},"usings":{"def":[{"localId":"1","locator":"1:1","annotation":[]}]}}}"#;
        let elmforge = r#"{"library":{"localId":"7","annotation":[],"identifier":{"id":"A"},
            "usings":{"def":[{"annotation":[],"localId":"9"}]}}}"#;
        assert_eq!(check(oracle, elmforge), Ok(()));
    }

    #[test]
    fn keeps_annotation_tags() {
        let oracle = r#"{"library":{"annotation":[{"type":"Annotation","t":[{"name":"x"}]}]}}"#;
        assert!(check(oracle, r#"{"library":{"annotation":[]}}"#).is_err());
    }

    #[test]
    fn matches_statements_by_key_and_compares_their_locators() {
        let oracle = r#"{"library":{"statements":{"def":[
            {"name":"B","locator":"2:1-2:10","expression":{"type":"Null","locator":"2:5"}},
            {"name":"A","locator":"1:1-1:10"}]}}}"#;
        let reordered = r#"{"library":{"statements":{"def":[
            {"name":"A","locator":"1:1-1:10"},
            {"name":"B","locator":"2:1-2:10","expression":{"type":"Null","locator":"9:9"}}]}}}"#;
        assert_eq!(check(oracle, reordered), Ok(()));

        let moved = reordered.replace("1:1-1:10", "1:2-1:10");
        let error = check(oracle, &moved).unwrap_err();
        assert!(error.contains(r#"statements.def["A"].locator"#), "{error}");
    }

    #[test]
    fn statement_keys_do_not_depend_on_field_order() {
        let def = |n: &str, operand: &str| {
            format!(
                r#"{{"name":"F","n":{n},"operand":[{{"operandTypeSpecifier":{{{operand}}}}}]}}"#
            )
        };
        let library = |defs: &[String]| {
            format!(
                r#"{{"library":{{"statements":{{"def":[{}]}}}}}}"#,
                defs.join(",")
            )
        };
        let oracle = library(&[
            def("1", r#""name":"z","type":"A""#),
            def("2", r#""name":"a","type":"B""#),
        ]);
        let elmforge = library(&[
            def("1", r#""type":"A","name":"z""#),
            def("2", r#""type":"B","name":"a""#),
        ]);
        assert_eq!(check(&oracle, &elmforge), Ok(()));
    }

    #[test]
    fn local_id_references_are_found_at_any_depth() {
        let retrieve = r#"{"library":{"x":[{"type":"Retrieve","codeProperty":"code"}]}}"#;
        assert_eq!(
            check_no_local_id_references(&parse(retrieve).unwrap()),
            Ok(())
        );
        for field in ["includedIn", "includeFrom"] {
            let referring = retrieve.replace("codeProperty", field);
            let error = check_no_local_id_references(&parse(&referring).unwrap()).unwrap_err();
            assert!(error.contains(field), "{error}");
        }
    }

    #[test]
    fn names_a_missing_statement() {
        let oracle = r#"{"library":{"statements":{"def":[{"name":"A"},{"name":"B"}]}}}"#;
        let elmforge = r#"{"library":{"statements":{"def":[{"name":"A"}]}}}"#;
        let error = check(oracle, elmforge).unwrap_err();
        assert!(error.contains(r#"statement "B""#), "{error}");
    }

    #[test]
    fn tolerates_extra_result_types_but_not_different_ones() {
        let oracle = r#"{"library":{"x":{"type":"Literal","value":"1"}}}"#;
        let extra = r#"{"library":{"x":{"type":"Literal","value":"1","resultTypeName":"I"}}}"#;
        assert_eq!(check(oracle, extra), Ok(()));
        assert!(check(extra, oracle).is_err());
        let other = extra.replace(r#""I""#, r#""D""#);
        assert!(check(extra, &other).is_err());
    }

    #[test]
    fn compares_numbers_by_text_and_empty_arrays_exactly() {
        let oracle = r#"{"library":{"v":1.50,"a":[]}}"#;
        assert!(check(oracle, r#"{"library":{"v":1.5,"a":[]}}"#).is_err());
        assert!(check(oracle, r#"{"library":{"v":1.50}}"#).is_err());
        assert_eq!(check(oracle, r#"{"library":{"a":[],"v":1.50}}"#), Ok(()));
    }

    #[test]
    fn reports_the_path_of_the_difference() {
        let oracle = r#"{"library":{"usings":{"def":[{"uri":"a"},{"uri":"b"}]}}}"#;
        let elmforge = r#"{"library":{"usings":{"def":[{"uri":"a"},{"uri":"c"}]}}}"#;
        let error = check(oracle, elmforge).unwrap_err();
        assert!(
            error.starts_with("ELM differs at library.usings.def[1].uri"),
            "{error}"
        );
    }
}
