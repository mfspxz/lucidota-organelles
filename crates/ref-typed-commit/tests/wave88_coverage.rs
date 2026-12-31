// Wave88: ref-typed-commit (14 tests at wave start).
use organelle_host::Host;
use organelle_typed::{InvocationEnvelope, LockRegistry, TypedDispatcher};
use serde_json::{json, Value};

fn dispatcher() -> TypedDispatcher {
    let d = TypedDispatcher::new(Host::new(), LockRegistry::with_go50());
    d.register_typed(ref_typed_commit::TypedCommit::new())
        .unwrap();
    d
}
fn env(op: &str, input: Value) -> InvocationEnvelope {
    let mut e = InvocationEnvelope::native("test", "tc", op, input);
    e.capabilities = vec![ref_typed_commit::COMMIT_CAPABILITY.to_string()];
    e
}

#[test]
fn valid_semantics_preserved() {
    let d = dispatcher();
    let ok = d
        .dispatch(env("commit", json!({"key":"greeting","value":"hello"})))
        .unwrap();
    assert_eq!(ok.output["seq"], json!(1));
    let id = ok.output["commit_id"].as_str().unwrap().to_string();
    let got = d
        .dispatch(env("get", json!({"commit_id": id.clone()})))
        .unwrap();
    assert_eq!(got.output["value"], json!("hello"));
    let ver = d.dispatch(env("verify", json!({"commit_id": id}))).unwrap();
    assert_eq!(ver.output["hash_matches"], json!(true));
    // Unknown well-formed id is honest not-found.
    let missing = d
        .dispatch(env("get", json!({"commit_id": "00".repeat(32)})))
        .unwrap();
    assert_eq!(missing.output["found"], json!(false));
}

#[test]
fn defect_null_value_cannot_commit() {
    // value:null is a present JSON value; Option<Value> decode dropped it.
    let d = dispatcher();
    let ok = d
        .dispatch(env("commit", json!({"key":"nothing","value":null})))
        .expect("committing JSON null must succeed");
    let id = ok.output["commit_id"].as_str().unwrap().to_string();
    let got = d.dispatch(env("get", json!({"commit_id": id}))).unwrap();
    assert_eq!(got.output["found"], json!(true));
    assert_eq!(got.output["value"], Value::Null);
}

#[test]
fn defect_unknown_and_cross_fields_ignored() {
    let d = dispatcher();
    for (op, input) in [
        ("commit", json!({"key":"a","value":1,"extra":true})),
        (
            "commit",
            json!({"key":"a","value":1,"commit_id":"00".repeat(32)}),
        ),
        ("get", json!({"commit_id":"00".repeat(32),"key":"a"})),
        ("verify", json!({"commit_id":"00".repeat(32),"value":1})),
        ("get", json!({"commit_id":"00".repeat(32),"typo_field":1})),
    ] {
        assert!(
            d.dispatch(env(op, input.clone())).is_err(),
            "{op} {input} accepted"
        );
    }
}

#[test]
fn defect_schemas_open_and_value_undeclared() {
    let m = ref_typed_commit::manifest_v1();
    for c in &m.base.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "op {}",
            c.op
        );
    }
    let commit = &m.base.contracts[0].input_schema;
    assert!(
        commit["properties"].get("value").is_some(),
        "value undeclared: {commit}"
    );
    assert!(commit["properties"]["key"].get("maxLength").is_some());
    for tc in &m.typed_contracts {
        assert_eq!(
            tc.output_schema["additionalProperties"],
            json!(false),
            "op {}",
            tc.op
        );
    }
    let get = m.typed_contracts.iter().find(|c| c.op == "get").unwrap();
    assert!(
        get.output_schema["properties"].get("value").is_some(),
        "get value undeclared"
    );
}

#[test]
fn defect_identity_strictness_and_echo() {
    let d = dispatcher();
    for key in [" padded", "padded ", "a\nb", "a\0b", ""] {
        assert!(
            d.dispatch(env("commit", json!({"key":key,"value":1})))
                .is_err(),
            "key {key:?} accepted"
        );
    }
    let long_key = "k".repeat(4097);
    assert!(d
        .dispatch(env("commit", json!({"key":long_key,"value":1})))
        .is_err());
    // Non-canonical commit ids are malformed, not Proven not-found.
    for id in [
        "AB".repeat(32),
        "ab".repeat(31),
        format!(" {} ", "ab".repeat(32)),
        "zz".repeat(32),
    ] {
        assert!(
            d.dispatch(env("get", json!({"commit_id":id.clone()})))
                .is_err(),
            "commit_id {id:?} accepted"
        );
        assert!(d.dispatch(env("verify", json!({"commit_id":id}))).is_err());
    }
    // Unknown-parent echo is bounded.
    let parent = "p".repeat(5000);
    let err = d
        .dispatch(env("commit", json!({"key":"a","value":1,"parent":parent})))
        .unwrap_err();
    assert!(
        format!("{err:?}").len() < 500,
        "echo unbounded: {}",
        format!("{err:?}").len()
    );
}

#[test]
fn defect_value_unbounded() {
    let d = dispatcher();
    let big = "x".repeat(1_000_001);
    assert!(
        d.dispatch(env("commit", json!({"key":"big","value":big})))
            .is_err(),
        "oversized value stored"
    );
    // Deeply nested value: iterative budget, no recursion blowup.
    let mut deep = json!(1);
    for _ in 0..500 {
        deep = json!([deep]);
    }
    assert!(
        d.dispatch(env("commit", json!({"key":"deep","value":deep})))
            .is_err(),
        "deep value stored"
    );
}
