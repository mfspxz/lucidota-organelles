use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn org() -> (Arc<Host>, Arc<dyn organelle_host::Organelle>) {
    (Host::new(), ref_kv_store::organelle())
}
fn call(
    h: &Host,
    o: &Arc<dyn organelle_host::Organelle>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    o.handle(
        &CallContext::new("t", vec!["kv.write".into()]),
        h,
        op,
        input,
    )
}
#[test]
fn valid_roundtrip_preserved() {
    let (h, o) = org();
    call(&h, &o, "put", json!({"key": "a", "value": null})).unwrap();
    let got = call(&h, &o, "get", json!({"key": "a"})).unwrap();
    assert_eq!(got, json!({"found": true, "key": "a", "value": null}));
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(1));
    assert_eq!(
        call(&h, &o, "delete", json!({"key": "a"})).unwrap()["existed"],
        json!(true)
    );
}
#[test]
fn put_unknown_field_rejected_nothing_stored() {
    // ttl was silently ignored; caller believed the entry would expire.
    let (h, o) = org();
    assert!(call(&h, &o, "put", json!({"key": "a", "value": 1, "ttl": 60})).is_err());
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(0));
}
#[test]
fn get_delete_list_unknown_fields_rejected() {
    let (h, o) = org();
    call(&h, &o, "put", json!({"key": "a", "value": 1})).unwrap();
    // default/prefix were silently ignored (full list / no default returned).
    assert!(call(&h, &o, "get", json!({"key": "zzz", "default": 9})).is_err());
    assert!(call(&h, &o, "list", json!({"prefix": "a"})).is_err());
    assert!(call(&h, &o, "delete", json!({"key": "a", "force": true})).is_err());
    assert_eq!(
        call(&h, &o, "get", json!({"key": "a"})).unwrap()["found"],
        json!(true)
    );
}
#[test]
fn manifest_schemas_closed_key_bounds_all_ops() {
    let m = ref_kv_store::organelle().manifest();
    assert_eq!(m.contracts.len(), 4);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        if c.op != "list" {
            assert_eq!(
                c.input_schema["properties"]["key"]["minLength"],
                json!(1),
                "{}",
                c.op
            );
            assert_eq!(
                c.input_schema["properties"]["key"]["maxLength"],
                json!(1024),
                "{}",
                c.op
            );
        }
    }
}
#[test]
fn escaped_string_value_cap_not_bypassed() {
    // 60000 quotes counted ~60002 bytes but serialize to 120002 (>100000 cap).
    let (h, o) = org();
    assert!(call(
        &h,
        &o,
        "put",
        json!({"key": "a", "value": "\"".repeat(60_000)})
    )
    .is_err());
    assert!(call(
        &h,
        &o,
        "put",
        json!({"key": "a", "value": "\u{1}".repeat(20_000)})
    )
    .is_err());
    assert_eq!(call(&h, &o, "list", json!({})).unwrap()["count"], json!(0));
}
#[test]
fn numeric_value_cap_not_bypassed() {
    // Numbers counted 8 bytes each; 12000 u64::MAX serialize to ~252000 bytes.
    let (h, o) = org();
    let big: Vec<u64> = vec![u64::MAX; 12_000];
    assert!(call(&h, &o, "put", json!({"key": "a", "value": big})).is_err());
    // Small numeric array still stored exactly.
    call(&h, &o, "put", json!({"key": "b", "value": [u64::MAX]})).unwrap();
    assert_eq!(
        call(&h, &o, "get", json!({"key": "b"})).unwrap()["value"],
        json!([u64::MAX])
    );
}
