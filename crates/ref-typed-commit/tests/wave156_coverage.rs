//! Wave156 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use organelle_typed::{
    EnvironmentCapsule, InvocationEnvelope, LockRegistry, TypedDispatcher, TypedOrganelle,
};
use ref_typed_commit::{manifest_v1, value_hash_for, CommitInput, TypedCommit, COMMIT_CAPABILITY};
use serde_json::{json, Value};
fn dispatcher() -> TypedDispatcher {
    let d = TypedDispatcher::new(Host::new(), LockRegistry::with_go50());
    d.register_typed(TypedCommit::new()).unwrap();
    d
}
fn env(op: &str, input: Value) -> InvocationEnvelope {
    let mut e = InvocationEnvelope::native("w156", "tc", op, input);
    e.capabilities = vec![COMMIT_CAPABILITY.to_string()];
    e
}
fn dispatch(d: &TypedDispatcher, op: &str, input: Value) -> Result<Value, String> {
    d.dispatch(env(op, input))
        .map(|o| o.output)
        .map_err(|e| format!("{e}"))
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave156() {
    let d = dispatcher();
    let ok = dispatch(&d, "commit", json!({"key": "greeting", "value": "hello"})).unwrap();
    let id = ok["commit_id"].as_str().unwrap().to_string();
    assert_eq!(
        dispatch(&d, "get", json!({"commit_id": id})).unwrap()["value"],
        json!("hello")
    );
    // Explicit genesis parent is the same commit (idempotent triple, pinned).
    let again = dispatch(
        &d,
        "commit",
        json!({"key": "greeting", "value": "hello", "parent": ""}),
    )
    .unwrap();
    assert_eq!(again["seq"], json!(1));
    // value: null is a present JSON value, distinct from missing (pinned).
    let n = dispatch(&d, "commit", json!({"key": "nothing", "value": null})).unwrap();
    let nid = n["commit_id"].as_str().unwrap().to_string();
    assert_eq!(
        dispatch(&d, "get", json!({"commit_id": nid})).unwrap()["value"],
        Value::Null
    );
    assert!(value_hash_for(&json!({"a": [1, 2, 3]})).is_ok());
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    let d = dispatcher();
    // Extended invisibles in the key identity were accepted.
    for key in ["a\u{e0100}b", "a\u{3164}b", "a\u{2800}b", "\u{fe0f}ab"] {
        assert!(
            dispatch(&d, "commit", json!({"key": key, "value": 1})).is_err(),
            "key {key:?} accepted"
        );
    }
    // Unknown-parent echo sanitized with truncation marker (direct
    // trait surface: host schema pattern rejects long parents first).
    let parent = format!("x\u{e0100}\u{3164}{}", "p".repeat(100));
    let capsule = EnvironmentCapsule::from_context(&CallContext::new("w156", vec![]));
    let host = Host::new();
    let e = TypedCommit::new()
        .handle_typed(
            &capsule,
            &*host,
            "commit",
            CommitInput {
                key: Some("a".into()),
                value: Some(json!(1)),
                parent: Some(parent),
                commit_id: None,
            },
        )
        .unwrap_err()
        .to_string();
    assert!(
        !e.contains('\u{e0100}') && !e.contains('\u{3164}'),
        "leaked {e:?}"
    );
    assert!(e.contains('\u{2026}'), "no marker {e}");
}

#[test]
fn missing_null_mistyped_distinct() {
    let d = dispatcher();
    has(
        &dispatch(&d, "commit", json!({"value": 1})).unwrap_err(),
        "key",
        "missing",
    );
    has(
        &dispatch(&d, "commit", json!({"key": "a"})).unwrap_err(),
        "value",
        "missing",
    );
    has(
        &dispatch(&d, "get", json!({})).unwrap_err(),
        "commit_id",
        "missing",
    );
    // Present null/mistyped key is a schema type error naming the
    // field, distinct from the missing-field error above.
    has(
        &dispatch(&d, "commit", json!({"key": null, "value": 1})).unwrap_err(),
        "key",
        "string",
    );
    has(
        &dispatch(&d, "commit", json!({"key": 1, "value": 1})).unwrap_err(),
        "key",
        "string",
    );
    // Cross-field rules name the field and the extra state.
    has(
        &dispatch(
            &d,
            "commit",
            json!({"key": "a", "value": 1, "commit_id": "00".repeat(32)}),
        )
        .unwrap_err(),
        "commit_id",
        "not accepted",
    );
    has(
        &dispatch(&d, "get", json!({"commit_id": "00".repeat(32), "key": "a"})).unwrap_err(),
        "key",
        "not accepted",
    );
    has(
        &dispatch(
            &d,
            "verify",
            json!({"commit_id": "00".repeat(32), "parent": ""}),
        )
        .unwrap_err(),
        "parent",
        "not accepted",
    );
}

#[test]
fn non_object_and_core_number_budget() {
    let d = dispatcher();
    // Non-object input is refused at the host schema layer.
    for v in [json!([]), json!(null), json!("x"), json!(1), json!(true)] {
        let e = dispatch(&d, "commit", v).unwrap_err();
        assert!(e.contains("object"), "{e}");
    }
    // Core defect: the value budget counted 8 bytes per node, but a
    // canonical i64::MIN is 20 bytes — 60k of them canonicalize to
    // ~1.26M bytes, over the 1,000,000 canonical-byte cap, yet committed.
    let big: Vec<i64> = vec![i64::MIN; 60_000];
    let e = value_hash_for(&json!(big)).unwrap_err();
    has(&e, "1000000", "canonical");
    assert!(
        dispatch(&d, "commit", json!({"key": "big", "value": big})).is_err(),
        "oversized canonical value committed"
    );
    assert!(value_hash_for(&json!(vec![i64::MIN; 100])).is_ok());
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest_v1()).unwrap();
    let by_op = |op: &str| {
        m["base"]["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()
            .clone()
    };
    assert_eq!(by_op("commit")["mutation_class"], json!("write"));
    assert_eq!(by_op("get")["mutation_class"], json!("read_only"));
    assert_eq!(by_op("verify")["mutation_class"], json!("read_only"));
    let s = m.to_string();
    for needle in ["invisible", "missing", "canonical"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}

#[test]
fn manifest_json_synced_and_duplicate_keys_rejected() {
    // No CLI surface exists for this typed organelle (dispatcher is the
    // surface) — duplicate keys rejected at typed decode; checked-in
    // manifest JSON carries the same declarations as code.
    let e = serde_json::from_str::<CommitInput>(r#"{"key":"a","key":"b","value":1}"#)
        .unwrap_err()
        .to_string();
    assert!(e.contains("duplicate"), "{e}");
    let from_file: Value =
        serde_json::from_str(include_str!("../manifests/typed-commit.v1.json")).unwrap();
    let by_op = |op: &str| {
        from_file["base"]["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()
            .clone()
    };
    assert_eq!(by_op("commit")["mutation_class"], json!("write"));
    assert_eq!(by_op("get")["mutation_class"], json!("read_only"));
    assert_eq!(by_op("verify")["mutation_class"], json!("read_only"));
    assert!(
        from_file["base"]["description"]
            .as_str()
            .unwrap()
            .contains("invisible"),
        "{from_file}"
    );
}
