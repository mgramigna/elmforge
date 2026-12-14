//! `to_json` writes the reference translator's shape for hand-built ELM, with no features on.

use elmforge_elm::{
    AccessModifier, Add, AnyExpressionDef, Comparable, Expression, ExpressionDef, FunctionDef,
    LanguageVersion, Library, LibraryStatements, Literal, MinVersion, QName, Quantity, Union,
    VersionedIdentifier, to_json,
};

const SYSTEM: &str = "urn:hl7-org:elm-types:r1";

fn integer(value: &str) -> Expression {
    Expression::Literal(Literal {
        local_id: None,
        locator: None,
        result_type_name: None,
        value_type: QName::new(SYSTEM, "Integer"),
        value: Some(value.to_owned()),
        annotation: Vec::new(),
        result_type_specifier: None,
    })
}

fn library(defs: Vec<AnyExpressionDef>) -> Library {
    Library {
        local_id: None,
        locator: None,
        result_type_name: None,
        annotation: Vec::new(),
        result_type_specifier: None,
        identifier: VersionedIdentifier {
            id: Some("Shape".to_owned()),
            system: None,
            version: None,
        },
        schema_identifier: VersionedIdentifier {
            id: Some("urn:hl7-org:elm".to_owned()),
            system: None,
            version: Some("r1".to_owned()),
        },
        directives: None,
        usings: None,
        includes: None,
        parameters: None,
        code_systems: None,
        value_sets: None,
        codes: None,
        concepts: None,
        contexts: None,
        statements: Some(LibraryStatements { def: defs }),
        info_defs: None,
    }
}

fn add() -> Add {
    Add {
        local_id: Some("3".to_owned()),
        locator: None,
        result_type_name: Some(QName::new(SYSTEM, "Integer")),
        annotation: Vec::new(),
        result_type_specifier: None,
        signature: Vec::new(),
        operand: Box::new([integer("1"), integer("2")]),
    }
}

#[test]
fn writes_type_first_lists_always_and_options_only_when_set() {
    let quantity = Expression::Quantity(Quantity {
        local_id: None,
        locator: None,
        result_type_name: None,
        value: Some("007.50".parse().unwrap()),
        unit: Some("mg".to_owned()),
        annotation: Vec::new(),
        result_type_specifier: None,
    });
    let defs = vec![
        AnyExpressionDef::ExpressionDef(ExpressionDef {
            local_id: None,
            locator: None,
            result_type_name: None,
            name: Some("Sum".to_owned()),
            context: Some("Unfiltered".to_owned()),
            access_level: Some(AccessModifier::Public),
            annotation: Vec::new(),
            result_type_specifier: None,
            expression: Some(Expression::Add(add())),
        }),
        AnyExpressionDef::FunctionDef(FunctionDef {
            local_id: None,
            locator: None,
            result_type_name: None,
            name: Some("Dose".to_owned()),
            context: Some("Unfiltered".to_owned()),
            access_level: None,
            external: None,
            fluent: Some(false),
            annotation: Vec::new(),
            result_type_specifier: None,
            expression: Some(quantity),
            operand: Vec::new(),
        }),
    ];
    let integer_json = |v: &str| {
        format!(
            r#"{{"type":"Literal","valueType":"{{{SYSTEM}}}Integer","value":"{v}","annotation":[]}}"#
        )
    };
    let expected = [
        r#"{"library":{"annotation":[],"#,
        r#""identifier":{"id":"Shape"},"schemaIdentifier":{"id":"urn:hl7-org:elm","version":"r1"},"#,
        r#""statements":{"def":["#,
        // An ExpressionDef sits in its declared slot, so it has no `type`; the explicit default is kept.
        r#"{"name":"Sum","context":"Unfiltered","accessLevel":"Public","annotation":[],"#,
        &format!(
            r#""expression":{{"type":"Add","localId":"3","resultTypeName":"{{{SYSTEM}}}Integer","annotation":[],"signature":[],"operand":[{},{}]}}}},"#,
            integer_json("1"),
            integer_json("2"),
        ),
        // A FunctionDef in an ExpressionDef slot is a subtype, so it is tagged.
        r#"{"type":"FunctionDef","name":"Dose","context":"Unfiltered","fluent":false,"annotation":[],"#,
        r#""expression":{"type":"Quantity","value":7.50,"unit":"mg","annotation":[]},"operand":[]}"#,
        "]}}}",
    ]
    .concat();
    assert_eq!(to_json(&library(defs)), expected);
}

#[test]
fn version_markers_cover_types_and_fields() {
    assert_eq!(add().min_version(), LanguageVersion::V1_5);

    let comparable = Expression::Comparable(Comparable {
        local_id: None,
        locator: None,
        result_type_name: None,
        annotation: Vec::new(),
        result_type_specifier: None,
        signature: Vec::new(),
        operand: Box::new([integer("1"), integer("2")]),
    });
    assert_eq!(comparable.min_version(), LanguageVersion::V2_0);

    let mut union = Union {
        local_id: None,
        locator: None,
        result_type_name: None,
        all: None,
        ordered: None,
        annotation: Vec::new(),
        result_type_specifier: None,
        signature: Vec::new(),
        operand: vec![integer("1"), integer("2")],
    };
    assert_eq!(union.min_version(), LanguageVersion::V1_5);
    union.ordered = Some(false);
    assert_eq!(union.min_version(), LanguageVersion::V2_0);

    // The library, definition and outer expression all have 1.5 shapes. Only the nested
    // type or explicitly populated field (even an explicit false) requires 2.0.
    for (child, result) in [
        (integer("1"), Ok(())),
        (comparable, Err("Comparable")),
        (Expression::Union(union), Err("Union")),
    ] {
        let mut outer = add();
        outer.operand[1] = child;
        let elm = library(vec![AnyExpressionDef::ExpressionDef(ExpressionDef {
            local_id: None,
            locator: None,
            result_type_name: None,
            name: Some("Nested".to_owned()),
            context: None,
            access_level: None,
            annotation: Vec::new(),
            result_type_specifier: None,
            expression: Some(Expression::Add(outer)),
        })]);
        assert_eq!(elm.min_version(), LanguageVersion::V1_5);
        assert_eq!(elm.check_version(LanguageVersion::V1_5), result);
        assert_eq!(elm.check_version(LanguageVersion::V2_0), Ok(()));
    }
    let mut elm = library(Vec::new());
    elm.info_defs = Some(elmforge_elm::LibraryInfoDefs { def: Vec::new() });
    assert_eq!(elm.check_version(LanguageVersion::V1_5), Err("Library"));
    assert_eq!(elm.check_version(LanguageVersion::V2_0), Ok(()));
}
