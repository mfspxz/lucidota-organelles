use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_hash_seal::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn valid_seal_verify_preserved_wave91() {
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
    // Exact integers beyond 2^53 stay distinct (no f64 rounding).
    let a = call("seal", json!({"data": 9007199254740992i64})).unwrap();
    let b = call("seal", json!({"data": 9007199254740993i64})).unwrap();
    assert_ne!(a["sha256"], b["sha256"]);
}
#[test]
fn unknown_op_and_field_echoes_bounded_masked() {
    let e = call(
        &format!("seal\u{1}{}", "x".repeat(5000)),
        json!({"data": 1}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{1}'), "{:?}", e.message);
    let mut input = serde_json::Map::new();
    input.insert("data".into(), json!(1));
    input.insert(format!("evil\u{202e}{}", "y".repeat(5000)), json!(2));
    let e = call("seal", Value::Object(input)).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
}
#[test]
fn verify_validates_digest_before_hashing_data() {
    // Mistyped digest was masked by the float-data error: data was
    // hashed (and refused) before the digest shape was ever checked.
    let e = call("verify", json!({"data": {"x": 1.5}, "sha256": 42})).unwrap_err();
    assert!(e.message.contains("sha256"), "{}", e.message);
    let e = call("verify", json!({"data": "x".repeat(2_000_000)})).unwrap_err();
    assert!(e.message.contains("sha256"), "{}", e.message);
}
#[test]
fn escape_expansion_counts_toward_data_cap() {
    // 200k control chars are 200k raw bytes but 1.2M canonical bytes
    // (\u0001 escapes); the 1M cap counted raw string bytes only.
    let data = "\u{1}".repeat(200_000);
    assert!(call("seal", json!({"data": data})).is_err());
}
#[test]
fn numeric_bytes_count_toward_data_cap() {
    // 60k i64::MIN values: ~1.26M canonical bytes, zero string bytes.
    let data = Value::Array(vec![json!(i64::MIN); 60_000]);
    assert!(call("seal", json!({"data": data})).is_err());
}
#[test]
fn structural_bytes_count_toward_data_cap() {
    // 90k small keys with null values: raw key bytes ~540k, canonical
    // form (quotes/colon/null/comma per entry) over 1M.
    let mut obj = serde_json::Map::new();
    for i in 0..90_000 {
        obj.insert(format!("k{i:05}"), Value::Null);
    }
    assert!(call("seal", json!({"data": Value::Object(obj)})).is_err());
}
