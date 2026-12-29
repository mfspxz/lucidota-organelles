use organelle_host::{CallContext, Host};
use serde_json::json;
fn validate(input: serde_json::Value) -> serde_json::Value {
    let h = Host::new();
    h.register(ref_json_validate::organelle()).unwrap();
    let ctx = CallContext::new("test", vec![]);
    // host input-schema gate may reject before the organelle runs;
    // either layer refusing is correct, never valid:true
    match h.call(&ctx, "jv", "validate", input) {
        Ok(o) => o.output,
        Err(e) => json!({"valid": false, "errors": [e.to_string()]}),
    }
}
fn direct(input: serde_json::Value) -> serde_json::Value {
    let ctx = CallContext::new("test", vec![]);
    ref_json_validate::organelle()
        .handle(&ctx, &*Host::new(), "validate", input)
        .unwrap()
}
fn vv(value: serde_json::Value, schema: serde_json::Value) -> serde_json::Value {
    validate(json!({"value": value, "schema": schema}))
}
#[test]
fn exact_valid_and_invalid() {
    assert_eq!(
        vv(json!(3), json!({"type": "integer", "minimum": 2}))["valid"],
        json!(true)
    );
    assert_eq!(
        vv(json!(1), json!({"type": "integer", "minimum": 2}))["valid"],
        json!(false)
    );
    assert_eq!(
        vv(json!("b"), json!({"enum": ["a", "b"]}))["valid"],
        json!(true)
    );
    assert_eq!(
        vv(json!("c"), json!({"enum": ["a", "b"]}))["valid"],
        json!(false)
    );
    let s = json!({"type": "object", "properties": {"a": {"type": "string"}}, "additionalProperties": false});
    assert_eq!(vv(json!({"a": "x"}), s.clone())["valid"], json!(true));
    assert_eq!(vv(json!({"a": "x", "b": 1}), s)["valid"], json!(false));
    // explicit null value is present and valid against null type
    assert_eq!(
        vv(json!(null), json!({"type": "null"}))["valid"],
        json!(true)
    );
    assert_eq!(
        vv(json!([1, 2]), json!({"type": "array", "minItems": 3}))["valid"],
        json!(false)
    );
}
#[test]
fn missing_value_or_schema_invalid() {
    for input in [
        json!({}),
        json!({"value": 1}),
        json!({"schema": {}}),
        json!({"schema": {"type": "null"}}),
    ] {
        let out = validate(input.clone());
        assert_eq!(out["valid"], json!(false), "input={input} out={out}");
        assert!(
            !out["errors"].as_array().unwrap().is_empty(),
            "input={input}"
        );
        // crate-level handle must also refuse, not valid:true
        let d = direct(input.clone());
        assert_eq!(d["valid"], json!(false), "direct input={input} out={d}");
    }
}
#[test]
fn nonobject_schema_and_input_invalid() {
    for schema in [json!("x"), json!(true), json!([]), json!(null), json!(42)] {
        let out = vv(json!(1), schema.clone());
        assert_eq!(out["valid"], json!(false), "schema={schema} out={out}");
    }
    for input in [json!(42), json!("x"), json!([1]), json!(null)] {
        let out = validate(input.clone());
        assert_eq!(out["valid"], json!(false), "input={input} out={out}");
    }
}
#[test]
fn malformed_schema_keywords_invalid() {
    for schema in [
        json!({"type": 123}),
        json!({"type": "nonsense"}),
        json!({"required": "a"}),
        json!({"required": [1]}),
        json!({"properties": []}),
        json!({"unknownKeywordXyz": 1}),
        json!({"minimum": 5, "maximum": 1}),
        json!({"enum": []}),
    ] {
        let out = vv(json!({"a": 1}), schema.clone());
        assert_eq!(out["valid"], json!(false), "schema={schema} out={out}");
        assert!(
            !out["errors"].as_array().unwrap().is_empty(),
            "schema={schema}"
        );
    }
}
#[test]
fn deep_and_huge_inputs_invalid() {
    // depth beyond cap refused, not stack-overflowed
    let mut deep = json!(1);
    for _ in 0..300 {
        deep = json!([deep]);
    }
    let out = vv(deep, json!({}));
    assert_eq!(out["valid"], json!(false), "{out}");
    let mut deep_schema = json!({"type": "integer"});
    for _ in 0..300 {
        deep_schema = json!({"type": "array", "items": deep_schema});
    }
    let out = vv(json!([1]), deep_schema);
    assert_eq!(out["valid"], json!(false), "{out}");
    let huge: Vec<u64> = (0..100_001).collect();
    let out = vv(json!(huge), json!({"type": "array"}));
    assert_eq!(out["valid"], json!(false), "huge array accepted");
    // modest nesting still valid
    let mut ok = json!(1);
    for _ in 0..10 {
        ok = json!([ok]);
    }
    assert_eq!(vv(ok, json!({"type": "array"}))["valid"], json!(true));
}
#[test]
fn unknown_op_not_found() {
    let h = Host::new();
    h.register(ref_json_validate::organelle()).unwrap();
    let ctx = CallContext::new("test", vec![]);
    let e = h
        .call(&ctx, "jv", "nope", json!({}))
        .unwrap_err()
        .to_string();
    assert!(e.contains("unknown op"), "{e}");
    let e = ref_json_validate::organelle()
        .handle(&ctx, &*Host::new(), "nope", json!({}))
        .unwrap_err();
    assert_eq!(e.code, "not_found");
    let m = ref_json_validate::organelle().manifest();
    assert_eq!(m.codon, "jv");
    assert_eq!(m.contracts.len(), 1);
    assert_eq!(m.contracts[0].op, "validate");
}
