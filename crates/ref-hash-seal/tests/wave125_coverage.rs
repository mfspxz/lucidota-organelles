// Wave125: ref-hash-seal 22 -> 28. 1 valid + 1 guard + 4 defect.
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_hash_seal::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_seal_verify_preserved_wave125() {
    let s = call("seal", json!({"data": {"b": 2, "a": [1, true, null]}})).unwrap();
    let d = s["sha256"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            "verify",
            json!({"data": {"a": [1, true, null], "b": 2}, "sha256": d})
        )
        .unwrap()["match"],
        json!(true)
    );
    assert!(call("seal", json!({"data": null})).is_ok());
    // Composed vs decomposed unicode are distinct canonical bytes.
    let a = call("seal", json!({"data": "café"})).unwrap();
    let b = call("seal", json!({"data": "cafe\u{301}"})).unwrap();
    assert_ne!(a["sha256"], b["sha256"]);
}
#[test]
fn guard_exact_caps_preserved_wave125() {
    // Pinned boundary: a string of exactly 1,000,000 chars seals.
    assert!(call("seal", json!({"data": "x".repeat(1_000_000)})).is_ok());
    assert!(call("seal", json!({"data": "x".repeat(1_000_001)})).is_err());
    // Node cap exact: root + 99,999 nulls = 100,000 nodes seals.
    assert!(call(
        "seal",
        json!({"data": Value::Array(vec![Value::Null; 99_999])})
    )
    .is_ok());
    assert!(call(
        "seal",
        json!({"data": Value::Array(vec![Value::Null; 100_000])})
    )
    .is_err());
}
#[test]
fn defect_echo_extended_invisible_and_marker() {
    let e = call(
        &format!("seal\u{fe0f}\u{115f}{}", "x".repeat(5000)),
        json!({"data": 1}),
    )
    .unwrap_err();
    assert!(
        !e.message.contains('\u{fe0f}') && !e.message.contains('\u{115f}'),
        "{:?}",
        e.message
    );
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
    let mut input = serde_json::Map::new();
    input.insert("data".into(), json!(1));
    input.insert(format!("evil\u{e0001}{}", "y".repeat(5000)), json!(2));
    let e = call("seal", Value::Object(input)).unwrap_err();
    assert!(
        !e.message.contains('\u{e0001}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
}
#[test]
fn defect_caller_errors_rejected_and_distinct() {
    // Caller-input errors were `failed`, indistinguishable from host faults.
    for (op, input) in [
        ("seal", json!([1])),
        ("seal", json!({})),
        ("seal", json!({"data": {"x": 1.5}})),
        ("seal", json!({"data": "x".repeat(1_000_001)})),
        ("verify", json!({"data": 1, "sha256": "XYZ"})),
    ] {
        let e = call(op, input).unwrap_err();
        assert_eq!(e.code, "rejected", "{op} -> {} {}", e.code, e.message);
    }
    // Missing sha256 collapsed into the malformed-digest message.
    let e = call("verify", json!({"data": 1})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = call("verify", json!({"data": 1, "sha256": 42})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message); // wave161 shape
}
#[test]
fn defect_canonical_byte_accounting_nested_quotes() {
    // Nested string/key quotes were not counted: canonical form over
    // the 1M cap sealed (90k x 10-char strings = ~1.17M canonical).
    let data = Value::Array(vec![json!("x".repeat(10)); 90_000]);
    assert!(call("seal", json!({"data": data})).is_err());
    // 60k keys of 11 chars with null values = ~1.08M canonical.
    let mut obj = serde_json::Map::new();
    for i in 0..60_000 {
        obj.insert(format!("k{i:010}"), Value::Null);
    }
    assert!(call("seal", json!({"data": Value::Object(obj)})).is_err());
}
#[test]
fn defect_manifest_schema_handler_alignment() {
    let m = ref_hash_seal::organelle().manifest();
    let mj = serde_json::to_value(&m).unwrap();
    for c in mj["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{} {c}", c["op"]);
        assert_eq!(c["input_schema"]["additionalProperties"], json!(false));
    }
    let seal = &mj["contracts"][0]["input_schema"]["properties"]["data"];
    assert!(
        seal["description"]
            .as_str()
            .unwrap_or("")
            .contains("1000000"),
        "{seal}"
    );
    let sha = &mj["contracts"][1]["input_schema"]["properties"]["sha256"];
    assert_eq!(sha["minLength"], json!(64));
    assert_eq!(sha["maxLength"], json!(64));
}
