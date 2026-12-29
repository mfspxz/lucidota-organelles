use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_hash_seal::organelle().handle(&CallContext::new("t", vec![]), &*h, op, input)
}
#[test]
fn seal_verify_exact_and_null_data() {
    let s = call("seal", json!({"data":null})).unwrap();
    let d = s["sha256"].as_str().unwrap().to_string();
    assert_eq!(d.len(), 64);
    assert_eq!(
        call("verify", json!({"data":null,"sha256":d})).unwrap()["match"],
        json!(true)
    );
    // array order matters, object key order does not
    let a = call("seal", json!({"data":[1,2]})).unwrap()["sha256"].clone();
    let b = call("seal", json!({"data":[2,1]})).unwrap()["sha256"].clone();
    assert_ne!(a, b);
}
#[test]
fn missing_data_rejected_not_sealed_as_null() {
    assert!(call("seal", json!({})).is_err());
    assert!(call("verify", json!({"sha256":"0".repeat(64)})).is_err());
    assert!(call("seal", json!(null)).is_err());
}
#[test]
fn missing_or_malformed_digest_rejected() {
    for i in [
        json!({"data":1}),
        json!({"data":1,"sha256":123}),
        json!({"data":1,"sha256":null}),
        json!({"data":1,"sha256":"abc"}),
        json!({"data":1,"sha256":"Z".repeat(64)}),
        json!({"data":1,"sha256":"A".repeat(64)}),
    ] {
        assert!(call("verify", i.clone()).is_err(), "{i}");
    }
    // well-formed but wrong digest is match:false, not an error
    let v = call("verify", json!({"data":1,"sha256":"0".repeat(64)})).unwrap();
    assert_eq!(v["match"], json!(false));
}
#[test]
fn deep_data_rejected() {
    let mut v = json!(1);
    for _ in 0..200 {
        v = json!([v]);
    }
    assert!(call("seal", json!({"data":v})).is_err());
}
#[test]
fn huge_data_rejected() {
    let big: Vec<i64> = (0..100_001).collect();
    assert!(call("seal", json!({"data":big})).is_err());
    let ok: Vec<i64> = (0..1000).collect();
    assert!(call("seal", json!({"data":ok})).is_ok());
}
#[test]
fn unknown_op_and_float_refused() {
    let e = call("nope", json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(call("seal", json!({"data":{"x":1.5}})).is_err());
}
