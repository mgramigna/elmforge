
use serde::{Deserialize, Serialize};
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ElementAttrs {
    #[serde(skip_serializing_if = "Option::is_none")] pub local_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub locator: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] pub result_type_name: Option<String>,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Unary {
    #[serde(flatten)] pub el: ElementAttrs,
    #[serde(default)] pub annotation: Vec<serde_json::Value>,
    #[serde(default)] pub signature: Vec<Expr>,
    pub operand: Box<Expr>,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Literal {
    #[serde(skip_serializing_if = "Option::is_none")] pub local_id: Option<String>,
    pub value_type: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub value: Option<String>,
    #[serde(default)] pub annotation: Vec<serde_json::Value>,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum Expr {
    Literal(Literal),
    Op0(Unary),
    Op1(Unary),
    Op2(Unary),
    Op3(Unary),
    Op4(Unary),
    Op5(Unary),
    Op6(Unary),
    Op7(Unary),
    Op8(Unary),
    Op9(Unary),
    Op10(Unary),
    Op11(Unary),
    Op12(Unary),
    Op13(Unary),
    Op14(Unary),
    Op15(Unary),
    Op16(Unary),
    Op17(Unary),
    Op18(Unary),
    Op19(Unary),
    Op20(Unary),
    Op21(Unary),
    Op22(Unary),
    Op23(Unary),
    Op24(Unary),
    Op25(Unary),
    Op26(Unary),
    Op27(Unary),
    Op28(Unary),
    Op29(Unary),
    Op30(Unary),
    Op31(Unary),
    Op32(Unary),
    Op33(Unary),
    Op34(Unary),
    Op35(Unary),
    Op36(Unary),
    Op37(Unary),
    Op38(Unary),
    Op39(Unary),
    Op40(Unary),
    Op41(Unary),
    Op42(Unary),
    Op43(Unary),
    Op44(Unary),
    Op45(Unary),
    Op46(Unary),
    Op47(Unary),
    Op48(Unary),
    Op49(Unary),
    Op50(Unary),
    Op51(Unary),
    Op52(Unary),
    Op53(Unary),
    Op54(Unary),
    Op55(Unary),
    Op56(Unary),
    Op57(Unary),
    Op58(Unary),
    Op59(Unary),
    Op60(Unary),
    Op61(Unary),
    Op62(Unary),
    Op63(Unary),
    Op64(Unary),
    Op65(Unary),
    Op66(Unary),
    Op67(Unary),
    Op68(Unary),
    Op69(Unary),
    Op70(Unary),
    Op71(Unary),
    Op72(Unary),
    Op73(Unary),
    Op74(Unary),
    Op75(Unary),
    Op76(Unary),
    Op77(Unary),
    Op78(Unary),
    Op79(Unary),
    Op80(Unary),
    Op81(Unary),
    Op82(Unary),
    Op83(Unary),
    Op84(Unary),
    Op85(Unary),
    Op86(Unary),
    Op87(Unary),
    Op88(Unary),
    Op89(Unary),
    Op90(Unary),
    Op91(Unary),
    Op92(Unary),
    Op93(Unary),
    Op94(Unary),
    Op95(Unary),
    Op96(Unary),
    Op97(Unary),
    Op98(Unary),
    Op99(Unary),
    Op100(Unary),
    Op101(Unary),
    Op102(Unary),
    Op103(Unary),
    Op104(Unary),
    Op105(Unary),
    Op106(Unary),
    Op107(Unary),
    Op108(Unary),
    Op109(Unary),
    Op110(Unary),
    Op111(Unary),
    Op112(Unary),
    Op113(Unary),
    Op114(Unary),
    Op115(Unary),
    Op116(Unary),
    Op117(Unary),
    Op118(Unary),
    Op119(Unary),
    Op120(Unary),
    Op121(Unary),
    Op122(Unary),
    Op123(Unary),
    Op124(Unary),
    Op125(Unary),
    Op126(Unary),
    Op127(Unary),
    Op128(Unary),
    Op129(Unary),
    Op130(Unary),
    Op131(Unary),
    Op132(Unary),
    Op133(Unary),
    Op134(Unary),
    Op135(Unary),
    Op136(Unary),
    Op137(Unary),
    Op138(Unary),
    Op139(Unary),
    Op140(Unary),
    Op141(Unary),
    Op142(Unary),
    Op143(Unary),
    Op144(Unary),
    Op145(Unary),
    Op146(Unary),
    Op147(Unary),
    Op148(Unary),
    Op149(Unary),
    Op150(Unary),
    Op151(Unary),
    Op152(Unary),
    Op153(Unary),
    Op154(Unary),
    Op155(Unary),
    Op156(Unary),
    Op157(Unary),
    Op158(Unary),
    Op159(Unary),
    Op160(Unary),
    Op161(Unary),
    Op162(Unary),
    Op163(Unary),
    Op164(Unary),
    Op165(Unary),
    Op166(Unary),
    Op167(Unary),
    Op168(Unary),
    Op169(Unary),
    Op170(Unary),
    Op171(Unary),
    Op172(Unary),
    Op173(Unary),
    Op174(Unary),
    Op175(Unary),
    Op176(Unary),
    Op177(Unary),
    Op178(Unary),
    Op179(Unary),
    Op180(Unary),
    Op181(Unary),
    Op182(Unary),
    Op183(Unary),
    Op184(Unary),
    Op185(Unary),
    Op186(Unary),
    Op187(Unary),
    Op188(Unary),
    Op189(Unary),
    Op190(Unary),
    Op191(Unary),
    Op192(Unary),
    Op193(Unary),
    Op194(Unary),
    Op195(Unary),
    Op196(Unary),
    Op197(Unary),
    Op198(Unary),
    Op199(Unary),
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct ExpressionDef { pub name: String }
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct FunctionDef { pub name: String, #[serde(default)] pub fluent: Option<bool> }
// `type` absent => ExpressionDef, "FunctionDef" => FunctionDef
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(untagged)]
pub enum Def {
    Function(TaggedFn),
    Expr(ExpressionDef),
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type")]
pub enum TaggedFn { FunctionDef(FunctionDef) }
fn main() {
    let lit = r#"{"valueType":"{urn:hl7-org:elm-types:r1}Integer","value":"1","annotation":[],"type":"Literal"}"#;
    let e: Expr = serde_json::from_str(lit).unwrap();
    println!("tag-last literal parsed; reserialized: {}", serde_json::to_string(&e).unwrap());
    let u = format!(r#"{{"type":"Op7","localId":"3","annotation":[],"operand":{}}}"#, lit);
    let e: Expr = serde_json::from_str(&u).unwrap();
    println!("flatten+tag: {}", serde_json::to_string(&e).unwrap());
    let r = serde_json::from_str::<Expr>(r#"{"type":"Nope"}"#);
    println!("unknown tag err: {}", r.unwrap_err());
    let r = serde_json::from_str::<Expr>(r#"{"type":"Literal","valueType":"x","bogus":1}"#);
    println!("unknown field accepted (no deny_unknown_fields): {}", r.is_ok());
    let d: Vec<Def> = serde_json::from_str(r#"[{"name":"A"},{"type":"FunctionDef","name":"F"}]"#).unwrap();
    println!("defs: {:?} -> {}", d, serde_json::to_string(&d).unwrap());
    let n = 20000;
    let mut s = String::from(r#"{"type":"Literal","valueType":"I","value":"0","annotation":[]}"#);
    for i in 0..n { s = format!(r#"{{"type":"Op{}","annotation":[],"signature":[],"operand":{}}}"#, i % 200, s); if i > 100 { break; } }
    let t = std::time::Instant::now();
    let mut lits = String::from("[");
    for i in 0..100000 { if i>0 { lits.push(','); } lits.push_str(r#"{"type":"Op150","localId":"1","annotation":[],"signature":[],"operand":{"type":"Literal","valueType":"I","value":"0","annotation":[]}}"#); }
    lits.push(']');
    let t0 = std::time::Instant::now();
    let v: Vec<Expr> = serde_json::from_str(&lits).unwrap();
    let dt_typed = t0.elapsed();
    let t1 = std::time::Instant::now();
    let w: serde_json::Value = serde_json::from_str(&lits).unwrap();
    let dt_value = t1.elapsed();
    let t2 = std::time::Instant::now();
    let out = serde_json::to_string(&v).unwrap();
    let dt_ser = t2.elapsed();
    println!("{} bytes; typed de {:?}, Value de {:?}, typed ser {:?} ({} B); deep nesting depth ok: {}", lits.len(), dt_typed, dt_value, dt_ser, out.len(), serde_json::from_str::<Expr>(&s).is_ok());
    let _ = (t, w);
    for depth in [60usize, 63, 64, 70, 130] {
        let mut s = String::from(r#"{"type":"Literal","valueType":"I","value":"0"}"#);
        for _ in 0..depth { s = format!(r#"{{"type":"Op1","operand":{}}}"#, s); }
        let typed = serde_json::from_str::<Expr>(&s).map(|_| ()).map_err(|e| e.to_string());
        let val = serde_json::from_str::<serde_json::Value>(&s).map(|_| ()).map_err(|e| e.to_string());
        println!("depth {depth}: typed {:?} value {:?}", typed, val);
    }
}
#[allow(dead_code)]
pub fn depth_test() {}
