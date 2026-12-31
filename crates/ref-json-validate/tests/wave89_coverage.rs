// Wave89: ref-json-validate (15 tests at wave start).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn direct(input: Value) -> Value {
    ref_json_validate::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            "validate",
            input,
        )
        .unwrap()
}
fn vv(value: Value, schema: Value) -> Value {
    direct(json!({"value": value, "schema": schema}))
}
#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        vv(json!({"a":1}), json!({"type":"object","required":["a"]}))["valid"],
        json!(true)
    );
    assert_eq!(
        vv(json!(null), json!({"type":"null"}))["valid"],
        json!(true)
    );
    assert_eq!(
        vv(json!(2), json!({"minimum":1,"maximum":3}))["valid"],
        json!(true)
    );
}
#[test]
fn manifest_schema_closed_and_value_declared() {
    let m = ref_json_validate::organelle().manifest();
    let s = &m.contracts[0].input_schema;
    assert_eq!(s["additionalProperties"], json!(false), "{s}");
    assert!(
        s["properties"].get("value").is_some(),
        "value undeclared: {s}"
    );
    assert_eq!(s["properties"]["schema"]["type"], json!("object"));
}
#[test]
fn error_echoes_bounded() {
    let big = "x".repeat(5000);
    let h = Host::new();
    let e = ref_json_validate::organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*h,
            &format!("op{big}"),
            json!({}),
        )
        .unwrap_err();
    assert!(e.message.len() <= 128, "op echo {}", e.message.len());
    let mut inp = json!({"value":1,"schema":{}});
    inp[format!("f{big}\u{1b}")] = json!(1);
    let out = direct(inp);
    assert_eq!(out["valid"], json!(false));
    let errs = out["errors"].as_array().unwrap();
    assert!(
        errs.iter().all(|e| e.as_str().unwrap().len() <= 256),
        "{errs:?}"
    );
    assert!(!errs[0].as_str().unwrap().contains('\u{1b}'));
    // many additional properties: error list itself is capped
    let mut val = serde_json::Map::new();
    for i in 0..5000 {
        val.insert(format!("k{i}"), json!(1));
    }
    let out = vv(
        Value::Object(val),
        json!({"type":"object","properties":{},"additionalProperties":false}),
    );
    assert_eq!(out["valid"], json!(false));
    assert!(
        out["errors"].as_array().unwrap().len() <= 101,
        "errors {}",
        out["errors"].as_array().unwrap().len()
    );
}
#[test]
fn additional_properties_schema_sanity_enforced() {
    // mistyped additionalProperties silently unenforced when no extra props
    assert_eq!(
        vv(
            json!({"a":1}),
            json!({"type":"object","properties":{"a":{}},"additionalProperties":"yes"})
        )["valid"],
        json!(false)
    );
    assert_eq!(
        vv(
            json!({"a":1}),
            json!({"type":"object","properties":{"a":{}},"additionalProperties":123})
        )["valid"],
        json!(false)
    );
    // malformed nested schema inside additionalProperties (probe does not recurse there)
    assert_eq!(
        vv(
            json!({"a":1}),
            json!({"type":"object","properties":{"a":{}},"additionalProperties":{"type":"nonsense"}})
        )["valid"],
        json!(false)
    );
    assert_eq!(
        vv(
            json!({"a":1}),
            json!({"type":"object","properties":{"a":{}},"additionalProperties":{"minLength":"x"}})
        )["valid"],
        json!(false)
    );
    // well-formed forms stay valid
    assert_eq!(
        vv(
            json!({"a":1,"b":"s"}),
            json!({"type":"object","properties":{"a":{}},"additionalProperties":{"type":"string"}})
        )["valid"],
        json!(true)
    );
    assert_eq!(
        vv(
            json!({"a":1}),
            json!({"type":"object","additionalProperties":true})
        )["valid"],
        json!(true)
    );
}
#[test]
fn exact_integer_bounds_beyond_f64() {
    // 2^53+1 minimum: f64 rounding made 2^53 pass as >= minimum
    let out = vv(
        json!(9007199254740992i64),
        json!({"minimum":9007199254740993i64}),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
    let out = vv(
        json!(9007199254740994i64),
        json!({"maximum":9007199254740993i64}),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
    assert_eq!(
        vv(
            json!(9007199254740993i64),
            json!({"minimum":9007199254740993i64,"maximum":9007199254740993i64})
        )["valid"],
        json!(true)
    );
    // nested bounds too
    let out = vv(
        json!({"a":9007199254740992i64}),
        json!({"type":"object","properties":{"a":{"minimum":9007199254740993i64}}}),
    );
    assert_eq!(out["valid"], json!(false), "{out}");
}
#[test]
fn large_enum_duplicate_check_not_quadratic() {
    let enm: Vec<Value> = (0..90_000i64).map(Value::from).collect();
    let t = std::time::Instant::now();
    let out = vv(json!(89_999), json!({"enum": enm}));
    assert_eq!(out["valid"], json!(true), "{out}");
    assert!(
        t.elapsed() < std::time::Duration::from_secs(10),
        "took {:?}",
        t.elapsed()
    );
    // duplicates still caught at scale
    let mut enm: Vec<Value> = (0..1000i64).map(Value::from).collect();
    enm.push(json!(1.0));
    assert_eq!(vv(json!(1), json!({"enum": enm}))["valid"], json!(false));
}
