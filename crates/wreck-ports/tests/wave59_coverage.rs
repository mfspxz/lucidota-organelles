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
fn valid_semantics_preserved() {
    let (h, o) = org();
    // Empty file content, nested path, internal-space path and name,
    // padded multi-line commit message all stay valid.
    call(
        &h,
        &o,
        "workspace_init",
        json!({"ws":"my ws","files":[
            {"path":"src/deep/a.txt","content":""},
            {"path":"a b.txt","content":"x"}
        ]}),
    )
    .unwrap();
    call(
        &h,
        &o,
        "workspace_fork",
        json!({"ws":"my ws","name":"chg-1"}),
    )
    .unwrap();
    let commit = call(
        &h,
        &o,
        "workspace_commit",
        json!({"ws":"my ws","fork":"chg-1","message":"  padded\nmessage  ",
               "files":[{"path":"src/deep/a.txt","content":"y"}]}),
    )
    .unwrap();
    assert_eq!(commit["head"].as_str().unwrap().len(), 40);
    let t = call(&h, &o, "token_for", json!({"repo":"owner/repo"})).unwrap();
    assert!(t["len"].as_u64().unwrap() > 16);
    // Absent scope still defaults empty on diff.
    let view = call(
        &h,
        &o,
        "workspace_diff",
        json!({"ws":"my ws","fork":"chg-1","change_id":"chg-1"}),
    )
    .unwrap();
    assert_eq!(view["change_id"], json!("chg-1"));
}

#[test]
fn unknown_top_level_fields_rejected() {
    let (h, o) = org();
    for (op, input) in [
        (
            "workspace_init",
            json!({"ws":"w1","files":[{"path":"a.txt","content":"x"}],"branch":"main"}),
        ),
        ("token_for", json!({"repo":"r1","ttl_secs":60})),
        ("token_revoke", json!({"repo":"r1","force":true})),
        (
            "token_adjudicate",
            json!({"repo":"r1","presented":"x","rotate":true}),
        ),
    ] {
        assert!(call(&h, &o, op, input.clone()).is_err(), "{op} {input}");
    }
    // Rejected init created no workspace.
    assert!(call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"f"})).is_err());
    init(&h, &o, "w1");
    assert!(call(
        &h,
        &o,
        "workspace_fork",
        json!({"ws":"w1","name":"chg-1","from":"base"})
    )
    .is_err());
    call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).unwrap();
    assert!(call(
        &h,
        &o,
        "workspace_commit",
        json!({"ws":"w1","fork":"chg-1","message":"m","amend":true,
               "files":[{"path":"a.txt","content":"y"}]})
    )
    .is_err());
    assert!(call(
        &h,
        &o,
        "workspace_diff",
        json!({"ws":"w1","fork":"chg-1","change_id":"chg-1","stat":true})
    )
    .is_err());
}

#[test]
fn manifest_schemas_closed() {
    let txt = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/wreck-ports.manifest.json"
    ))
    .unwrap();
    let v: Value = serde_json::from_str(&txt).unwrap();
    let contracts = v["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 8);
    for c in contracts {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "op {} schema open",
            c["op"]
        );
    }
    let init = contracts
        .iter()
        .find(|c| c["op"] == json!("workspace_init"))
        .unwrap();
    assert_eq!(
        init["input_schema"]["properties"]["files"]["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        init["input_schema"]["properties"]["ws"]["maxLength"],
        json!(256)
    );
}

#[test]
fn canonical_workspace_repo_change_names() {
    let (h, o) = org();
    for ws in [" w1", "w1 ", "   ", "w\n1", "w\t1"] {
        assert!(
            call(
                &h,
                &o,
                "workspace_init",
                json!({"ws":ws,"files":[{"path":"a.txt","content":"x"}]})
            )
            .is_err(),
            "ws {ws:?}"
        );
    }
    for repo in [" r1", "r1 ", "  ", "r\n1"] {
        assert!(
            call(&h, &o, "token_for", json!({"repo":repo})).is_err(),
            "repo {repo:?}"
        );
        assert!(
            call(&h, &o, "token_revoke", json!({"repo":repo})).is_err(),
            "repo {repo:?}"
        );
    }
    init(&h, &o, "w1");
    call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).unwrap();
    call(
        &h,
        &o,
        "workspace_commit",
        json!({"ws":"w1","fork":"chg-1","message":"m",
               "files":[{"path":"a.txt","content":"y"}]}),
    )
    .unwrap();
    for change_id in [" chg-1", "chg-1 ", "chg\n1"] {
        assert!(
            call(
                &h,
                &o,
                "workspace_diff",
                json!({"ws":"w1","fork":"chg-1","change_id":change_id})
            )
            .is_err(),
            "change_id {change_id:?}"
        );
    }
}

#[test]
fn nested_git_and_control_paths_rejected() {
    let (h, o) = org();
    for path in [
        "sub/.git/config",
        "a/.GIT/config",
        "a/.git",
        "a\nb.txt",
        "a\tb.txt",
        "é.txt",
        "a/ b.txt",
        "a/b.txt ",
    ] {
        assert!(
            call(
                &h,
                &o,
                "workspace_init",
                json!({"ws":"w1","files":[{"path":path,"content":"x"}]})
            )
            .is_err(),
            "path {path:?}"
        );
    }
    // No workspace was created by the rejected inits.
    assert!(call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"f"})).is_err());
    init(&h, &o, "w1");
}

#[test]
fn file_entry_and_scope_unknown_fields_rejected() {
    let (h, o) = org();
    // A mode field would be silently dropped: the file lands
    // non-executable while the caller believes otherwise.
    assert!(call(
        &h,
        &o,
        "workspace_init",
        json!({"ws":"w1","files":[{"path":"run.sh","content":"#!/bin/sh\n","mode":"executable"}]})
    )
    .is_err());
    init(&h, &o, "w1");
    call(&h, &o, "workspace_fork", json!({"ws":"w1","name":"chg-1"})).unwrap();
    call(
        &h,
        &o,
        "workspace_commit",
        json!({"ws":"w1","fork":"chg-1","message":"m",
               "files":[{"path":"a.txt","content":"y"}]}),
    )
    .unwrap();
    for scope in [
        json!([{"kind":"file","path":"a.txt","bogus":1}]),
        json!([{"kind":"symbol","name":"f","path":"a.txt"}]),
        json!([{"kind":"contract","id":"c1","extra":true}]),
    ] {
        assert!(
            call(
                &h,
                &o,
                "workspace_diff",
                json!({"ws":"w1","fork":"chg-1","change_id":"chg-1","scope":scope})
            )
            .is_err(),
            "scope {scope}"
        );
    }
    // Well-formed scope entries of each kind still work.
    let view = call(
        &h,
        &o,
        "workspace_diff",
        json!({"ws":"w1","fork":"chg-1","change_id":"chg-1","scope":[
            {"kind":"file","path":"a.txt"},
            {"kind":"symbol","name":"f"},
            {"kind":"contract","id":"c1"}
        ]}),
    )
    .unwrap();
    assert_eq!(view["change_id"], json!("chg-1"));
}
