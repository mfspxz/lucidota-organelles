use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_hash_seal::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_seal_verify_preserved() {
    let data = json!({"a": [1, true, null, "x"]});
    let s = call("seal", json!({"data": data})).unwrap();
    let d = s["sha256"].as_str().unwrap().to_string();
    assert_eq!(
        call(
            "verify",
            json!({"data": {"a": [1, true, null, "x"]}, "sha256": d})
        )
        .unwrap()["match"],
        json!(true)
    );
    assert_eq!(
        call("verify", json!({"data": 1, "sha256": "0".repeat(64)})).unwrap()["match"],
        json!(false)
    );
    // Explicit null data remains valid.
    assert!(call("seal", json!({"data": null})).is_ok());
}
#[test]
fn seal_unknown_field_rejected() {
    // algorithm:"md5" was silently ignored; caller believed md5 sealing.
    assert!(call("seal", json!({"data": 1, "algorithm": "md5"})).is_err());
    assert!(call("seal", json!({"data": 1, "dataa": 2})).is_err());
}
#[test]
fn verify_unknown_field_rejected() {
    let d = "0".repeat(64);
    assert!(call("verify", json!({"data": 1, "sha256": d, "strict": true})).is_err());
    assert!(call(
        "verify",
        json!({"data": 1, "sha256": "0".repeat(64), "sha": "x"})
    )
    .is_err());
}
#[test]
fn manifest_schemas_closed_and_digest_patterned() {
    let m = ref_hash_seal::organelle().manifest();
    assert_eq!(m.contracts.len(), 2);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
    let verify = m.contracts.iter().find(|c| c.op == "verify").unwrap();
    assert_eq!(
        verify.input_schema["properties"]["sha256"]["pattern"],
        json!("^[0-9a-f]{64}$")
    );
}
#[test]
fn huge_string_data_rejected() {
    // Node/depth caps existed but a single unbounded string bypassed them.
    assert!(call("seal", json!({"data": "x".repeat(1_000_001)})).is_err());
    assert!(call("seal", json!({"data": "x".repeat(1_000_000)})).is_ok());
}
#[test]
fn aggregate_string_and_key_bytes_capped() {
    let many: Vec<String> = (0..2000).map(|_| "x".repeat(600)).collect();
    assert!(call("seal", json!({"data": many})).is_err());
    let mut obj = serde_json::Map::new();
    obj.insert("k".repeat(1_000_001), json!(1));
    assert!(call("seal", json!({"data": Value::Object(obj)})).is_err());
}
