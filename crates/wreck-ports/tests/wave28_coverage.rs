use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;

fn org() -> (Arc<Host>, Arc<dyn organelle_host::Organelle>) {
    (Host::new(), wreck_ports::ports_organelle())
}
fn call(
    h: &Host,
    o: &Arc<dyn organelle_host::Organelle>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    o.handle(
        &CallContext::new(
            "t",
            vec!["wp.workspace".into(), "wp.merge".into(), "wp.tokens".into()],
        ),
        h,
        op,
        input,
    )
}
fn init(h: &Host, o: &Arc<dyn organelle_host::Organelle>, ws: &str) -> Value {
    call(
        h,
        o,
        "workspace_init",
        json!({"ws":ws,"files":[{"path":"a.txt","content":"hello"}]}),
    )
    .unwrap()
}

#[test]
fn duplicate_workspace_rejected_original_intact() {
    let (h, o) = org();
    let first = init(&h, &o, "w1");
    assert_eq!(first["base"].as_str().unwrap().len(), 40);
    assert!(call(
        &h,
        &o,
        "workspace_init",
        json!({"ws":"w1","files":[{"path":"b.txt","content":"other"}]})
    )
    .is_err());
    // Original workspace still usable.
    call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).unwrap();
    assert!(call(
        &h,
        &o,
        "workspace_init",
        json!({"ws":"","files":[{"path":"a.txt","content":"x"}]})
    )
    .is_err());
    assert!(call(&h, &o, "workspace_init", json!({"ws":"w2","files":[]})).is_err());
}

#[test]
fn traversing_or_duplicate_file_paths_rejected() {
    let (h, o) = org();
    for files in [
        json!([{"path":"../evil.txt","content":"x"}]),
        json!([{"path":"/abs.txt","content":"x"}]),
        json!([{"path":".git/config","content":"x"}]),
        json!([{"path":"a/../../evil.txt","content":"x"}]),
        json!([{"path":"","content":"x"}]),
        json!([{"path":"a.txt","content":"x"},{"path":"a.txt","content":"y"}]),
        json!([{"path":"a\\b.txt","content":"x"}]),
    ] {
        assert!(
            call(&h, &o, "workspace_init", json!({"ws":"w1","files":files})).is_err(),
            "{files}"
        );
    }
    // No workspace was created by the rejected inits.
    assert!(call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"f"})).is_err());
    // Nested normal paths still work.
    call(
        &h,
        &o,
        "workspace_init",
        json!({"ws":"w1","files":[{"path":"src/deep/a.txt","content":"x"}]}),
    )
    .unwrap();
}

#[test]
fn duplicate_or_traversing_fork_rejected() {
    let (h, o) = org();
    init(&h, &o, "w1");
    call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).unwrap();
    assert!(call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).is_err());
    for name in ["../evil", "a/b", "", "..", "."] {
        assert!(
            call(&h, &o, "workspace_fork", json!({"ws":"w1","name":name})).is_err(),
            "{name}"
        );
    }
}

#[test]
fn commit_validation_and_exact_head() {
    let (h, o) = org();
    init(&h, &o, "w1");
    call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).unwrap();
    for input in [
        json!({"ws":"w1","fork":"chg-1","message":"","files":[{"path":"a.txt","content":"y"}]}),
        json!({"ws":"w1","fork":"chg-1","message":"m","files":[{"path":"../evil","content":"y"}]}),
        json!({"ws":"w1","fork":"chg-1","message":"m","files":[]}),
        json!({"ws":"w1","fork":"nope","message":"m","files":[{"path":"a.txt","content":"y"}]}),
    ] {
        assert!(
            call(&h, &o, "workspace_commit", input.clone()).is_err(),
            "{input}"
        );
    }
    let commit = call(
        &h,
        &o,
        "workspace_commit",
        json!({"ws":"w1","fork":"chg-1","message":"change","files":[{"path":"a.txt","content":"hello world"}]}),
    )
    .unwrap();
    assert_eq!(commit["head"].as_str().unwrap().len(), 40);
}

#[test]
fn diff_scope_mistyped_rejected_absent_preserved() {
    let (h, o) = org();
    init(&h, &o, "w1");
    call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).unwrap();
    call(
        &h,
        &o,
        "workspace_commit",
        json!({"ws":"w1","fork":"chg-1","message":"change","files":[{"path":"a.txt","content":"hello world"}]}),
    )
    .unwrap();
    // Absent scope defaults to empty.
    let view = call(
        &h,
        &o,
        "workspace_diff",
        json!({"ws":"w1","fork":"chg-1","change_id":"chg-1"}),
    )
    .unwrap();
    assert_eq!(view["change_id"], json!("chg-1"));
    // Present mistyped scope must not silently become empty.
    for scope in [
        json!("a.txt"),
        json!(1),
        json!([{"bogus":true}]),
        json!(null),
    ] {
        assert!(
            call(
                &h,
                &o,
                "workspace_diff",
                json!({"ws":"w1","fork":"chg-1","change_id":"chg-1","scope":scope})
            )
            .is_err(),
            "{scope}"
        );
    }
    assert!(call(
        &h,
        &o,
        "workspace_diff",
        json!({"ws":"w1","fork":"chg-1","change_id":""})
    )
    .is_err());
}

#[test]
fn token_ops_validate_and_roundtrip() {
    let (h, o) = org();
    assert!(call(&h, &o, "token_for", json!({"repo":""})).is_err());
    assert!(call(&h, &o, "token_for", json!({"repo":"r".repeat(257)})).is_err());
    assert!(call(&h, &o, "token_revoke", json!({"repo":""})).is_err());
    let t = call(&h, &o, "token_for", json!({"repo":"r1"})).unwrap();
    assert!(t["len"].as_u64().unwrap() > 16);
    // Wave92: token_prefix leaked live token plaintext; removed.
    assert!(t.get("token_prefix").is_none());
    let adj = call(
        &h,
        &o,
        "token_adjudicate",
        json!({"repo":"r1","presented":"bogus"}),
    )
    .unwrap();
    assert_eq!(adj["adjudication"], json!("superseded"));
    assert!(call(
        &h,
        &o,
        "token_adjudicate",
        json!({"repo":"r1","presented":"p".repeat(4097)})
    )
    .is_err());
    let revoked = call(&h, &o, "token_revoke", json!({"repo":"r1"})).unwrap();
    assert_eq!(revoked["revoked"], json!(true));
    assert!(call(&h, &o, "nope", json!({})).is_err());
}
