//! Wave159 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, HostRef, OrganelleError};
use ref_edge_worker_shell::{organelle, GateConfig, SecretGate};
use serde_json::{json, Value};
use std::path::PathBuf;
struct NullHost;
impl HostRef for NullHost {
    fn call_organelle(
        &self,
        _c: &str,
        _t: &str,
        _codon: &str,
        _op: &str,
        _i: Value,
    ) -> Result<Value, OrganelleError> {
        Err(OrganelleError::failed("null"))
    }
    fn approve_write_path(&self, _r: &str) -> Result<PathBuf, OrganelleError> {
        Err(OrganelleError::new("denied", "null"))
    }
    fn approve_egress(&self, _u: &str) -> Result<(), OrganelleError> {
        Err(OrganelleError::new("denied", "null"))
    }
}
fn call(op: &str, input: Value) -> Result<Value, OrganelleError> {
    organelle().handle(
        &CallContext::new("t", vec!["edge.shell".into()]),
        &NullHost,
        op,
        input,
    )
}
fn route(path: &str) -> Value {
    call(
        "match_route",
        json!({"routes":[{"method":"GET","pattern":"/v1/items"}],"method":"GET","path":path}),
    )
    .unwrap()
}
#[test]
fn valid_semantics_preserved_wave159() {
    assert_eq!(route("/v1/items")["matched"], json!(true));
    assert_eq!(route("/v1/other")["matched"], json!(false));
    let out = call("secret_eq", json!({"a": "s3cret", "b": "s3cret"})).unwrap();
    assert_eq!(out["equal"], json!(true));
    let out = call("ok_envelope", json!({"value": {"x": 1}})).unwrap();
    assert_eq!(out["body"]["ok"], json!(true));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let field = format!("admin\u{2800}{}", "x".repeat(200));
    let mut input = json!({"value": {}});
    input[field] = json!(true);
    let e = call("ok_envelope", input).unwrap_err();
    assert!(!e.message.contains('\u{2800}'), "leaked {:?}", e.message);
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    // Extended-invisible paths/patterns/gate knobs were admitted.
    assert!(call(
        "match_route",
        json!({"routes":[{"method":"GET","pattern":"/v1/items"}],"method":"GET","path":"/v1/items\u{2800}"})
    )
    .is_err());
    assert!(call(
        "match_route",
        json!({"routes":[{"method":"GET","pattern":"/v1/it\u{2800}ems"}],"method":"GET","path":"/v1/items"})
    )
    .is_err());
    for cfg in [
        GateConfig {
            header: "x-secret".into(),
            secret_env: "SEC\u{2800}RET".into(),
            exempt: vec![],
            query_param: None,
        },
        GateConfig {
            header: "x-secret".into(),
            secret_env: "SECRET".into(),
            exempt: vec!["/health\u{2800}".into()],
            query_param: None,
        },
        GateConfig {
            header: "x-secret".into(),
            secret_env: "SECRET".into(),
            exempt: vec![],
            query_param: Some("key\u{e0001}".into()),
        },
    ] {
        assert!(SecretGate::new(cfg).is_err(), "gate lookalike admitted");
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call("match_route", json!({"routes": [], "path": "/x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("method") && m.contains("missing"), "{m}");
    let m = call(
        "match_route",
        json!({"routes": [], "method": null, "path": "/x"}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("method") && m.contains("null"), "{m}");
    let m = call(
        "match_route",
        json!({"routes": [], "method": 3, "path": "/x"}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("method") && m.contains("number"), "{m}");
    let m = call("match_route", json!({"method": "GET", "path": "/x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("routes") && m.contains("missing"), "{m}");
    let m = call(
        "match_route",
        json!({"routes": null, "method": "GET", "path": "/x"}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("routes") && m.contains("null"), "{m}");
    let m = call("error_envelope", json!({"code": "x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("status") && m.contains("missing"), "{m}");
    let m = call("error_envelope", json!({"status": null, "code": "x"}))
        .unwrap_err()
        .message;
    assert!(m.contains("status") && m.contains("null"), "{m}");
    let m = call("secret_eq", json!({"b": "x"})).unwrap_err().message;
    assert!(m.contains('a') && m.contains("missing"), "{m}");
    let m = call("secret_eq", json!({"a": null, "b": "x"}))
        .unwrap_err()
        .message;
    assert!(m.contains('a') && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_core_char_cap_and_path() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let e = call("ok_envelope", v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
        assert_eq!(e.code, "rejected");
    }
    // Core 1: schema maxLength counts characters; secret_eq counted
    // bytes and refused schema-valid multibyte values.
    let s = "é".repeat(5000);
    let out = call("secret_eq", json!({"a": s, "b": s})).unwrap();
    assert_eq!(out["equal"], json!(true));
    // Core 2: empty path segments collapsed, so a non-canonical path
    // matched a canonical pattern (gate exemptions are exact/prefix,
    // so the two layers disagreed about the same path).
    assert_eq!(route("/v1//items")["matched"], json!(false));
    assert_eq!(route("/v1/items/")["matched"], json!(false));
    assert_eq!(route("//v1/items")["matched"], json!(false));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "null", "characters"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_unknown_op_lookalike_not_accepted() {
    assert!(call("match_route\u{2800}", json!({})).is_err());
    let e = call("secret_eq\u{e0001}", json!({})).unwrap_err();
    assert!(!e.message.contains('\u{e0001}'), "{:?}", e.message);
}
