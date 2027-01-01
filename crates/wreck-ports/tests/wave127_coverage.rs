use organelle_host::{CallContext, Host, Organelle};
use serde_json::{json, Value};
use std::sync::Arc;
use wreck_ports::{ports_organelle, ports_organelle_with_key};

fn call(
    o: &Arc<dyn Organelle>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn valid_token_and_workspace_preserved() {
    let o = ports_organelle();
    let t = call(&o, "token_for", json!({"repo": "r1"})).unwrap();
    assert!(t["len"].as_u64().unwrap() > 16);
    let init = call(
        &o,
        "workspace_init",
        json!({"ws": "w1", "files": [{"path": "a.txt", "content": "hello"}]}),
    )
    .unwrap();
    assert_eq!(init["base"].as_str().unwrap().len(), 40);
    call(&o, "workspace_fork", json!({"ws": "w1", "name": "chg-1"})).unwrap();
    let commit = call(
        &o,
        "workspace_commit",
        json!({"ws": "w1", "fork": "chg-1", "message": "change",
               "files": [{"path": "a.txt", "content": "hello world"}]}),
    )
    .unwrap();
    assert_eq!(commit["head"].as_str().unwrap().len(), 40);
}

#[test]
fn extended_invisible_identities_rejected_and_echoes_sanitized() {
    let o = ports_organelle();
    for bad in [
        "r\u{fe0f}",
        "r\u{e0041}",
        "r\u{3164}",
        "r\u{2800}",
        "r\u{34f}",
    ] {
        assert!(
            call(&o, "token_for", json!({"repo": bad})).is_err(),
            "repo {bad:?} accepted"
        );
    }
    let e = call(&o, "x\u{fe0f}\u{3164}", json!({})).unwrap_err();
    assert!(!e.message.contains('\u{fe0f}') && !e.message.contains('\u{3164}'));
}

#[test]
fn missing_vs_mistyped_fields_distinct() {
    let o = ports_organelle();
    let missing = call(&o, "token_for", json!({})).unwrap_err();
    let mistyped = call(&o, "token_for", json!({"repo": 42})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    let missing = call(&o, "workspace_init", json!({"ws": "w1"})).unwrap_err();
    let mistyped = call(&o, "workspace_init", json!({"ws": "w1", "files": "a.txt"})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
    let missing = call(&o, "token_adjudicate", json!({"repo": "r1"})).unwrap_err();
    let mistyped = call(
        &o,
        "token_adjudicate",
        json!({"repo": "r1", "presented": 42}),
    )
    .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("mistyped"),
        "{}",
        mistyped.message
    );
}

#[test]
fn unknown_workspace_merge_does_not_consume_verdict_token() {
    use wreck_protocol::{ChangeClaim, DecisionRecord, PolicyResult, Sha, Verdict};
    let key = [0x5au8; 32];
    let o = ports_organelle_with_key(key);
    let init = call(
        &o,
        "workspace_init",
        json!({"ws": "w1", "files": [{"path": "a.txt", "content": "hello"}]}),
    )
    .unwrap();
    let base = init["base"].as_str().unwrap().to_string();
    call(&o, "workspace_fork", json!({"ws": "w1", "name": "chg-1"})).unwrap();
    let commit = call(
        &o,
        "workspace_commit",
        json!({"ws": "w1", "fork": "chg-1", "message": "change",
               "files": [{"path": "a.txt", "content": "hello world"}]}),
    )
    .unwrap();
    let head = commit["head"].as_str().unwrap().to_string();
    let claim = ChangeClaim::propose(
        "chg-1",
        "agent-1",
        "task-1",
        Sha::new(&base).unwrap(),
        Sha::new(&head).unwrap(),
        "test",
    )
    .unwrap();
    let mut rec = DecisionRecord::draft(
        &claim,
        Verdict::Accept,
        vec![],
        vec![],
        1,
        1,
        0,
        vec![],
        PolicyResult {
            pass: true,
            rule: "r".into(),
        },
        "GENESIS",
    )
    .unwrap();
    rec.seal(&key, "wreck-govern", "2026-12-26T00:00:00Z")
        .unwrap();
    let token = serde_json::to_value(&rec).unwrap();
    let claim_v = serde_json::to_value(&claim).unwrap();
    // A typo'd workspace name burned the single-use token before the
    // workspace was ever looked up.
    let e = call(
        &o,
        "workspace_merge",
        json!({"ws": "nope", "claim": claim_v.clone(), "verdict_token": token.clone()}),
    )
    .unwrap_err();
    assert!(e.message.contains("unknown workspace"), "{}", e.message);
    let merged = call(
        &o,
        "workspace_merge",
        json!({"ws": "w1", "claim": claim_v, "verdict_token": token}),
    )
    .expect("token must survive the unknown-workspace denial");
    assert_eq!(merged["merge_sha"].as_str().unwrap().len(), 40);
}

#[test]
fn scope_claim_and_token_schemas_typed() {
    let o = ports_organelle();
    let m = o.manifest();
    let diff = m
        .contracts
        .iter()
        .find(|c| c.op == "workspace_diff")
        .unwrap();
    let items = &diff.input_schema["properties"]["scope"]["items"];
    assert_eq!(
        items["properties"]["kind"]["enum"],
        json!(["file", "symbol", "contract"]),
        "scope item kind untyped: {items}"
    );
    assert_eq!(items["properties"]["path"]["maxLength"], json!(4096));
    assert_eq!(items["properties"]["name"]["maxLength"], json!(256));
    assert_eq!(items["properties"]["id"]["maxLength"], json!(256));
    let merge = m
        .contracts
        .iter()
        .find(|c| c.op == "workspace_merge")
        .unwrap();
    let claim = &merge.input_schema["properties"]["claim"];
    assert_eq!(claim["additionalProperties"], json!(false), "{claim}");
    assert_eq!(claim["properties"]["change_id"]["maxLength"], json!(256));
    assert_eq!(claim["properties"]["scope"]["maxItems"], json!(1000));
    let token = &merge.input_schema["properties"]["verdict_token"];
    assert_eq!(token["additionalProperties"], json!(false), "{token}");
    assert!(token["properties"]["decision_hash"].is_object());
}

#[test]
fn unknown_repo_revoke_and_adjudicate_do_not_mint_custody() {
    let o = ports_organelle();
    // Revoking a never-minted repo reported success.
    let e = call(&o, "token_revoke", json!({"repo": "never"})).unwrap_err();
    assert!(e.message.contains("unknown repo"), "{}", e.message);
    // Adjudicating bogus repos filled the 1024-repo custody cap,
    // blocking legitimate mints.
    for i in 0..1025 {
        call(
            &o,
            "token_adjudicate",
            json!({"repo": format!("bogus-{i}"), "presented": "x"}),
        )
        .unwrap();
    }
    assert!(call(&o, "token_for", json!({"repo": "legit"})).is_ok());
    call(&o, "token_revoke", json!({"repo": "legit"})).unwrap();
    assert!(call(&o, "token_revoke", json!({"repo": "legit"})).is_err());
}
