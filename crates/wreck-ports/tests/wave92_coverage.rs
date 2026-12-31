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
    let a = call(
        &o,
        "token_adjudicate",
        json!({"repo": "r1", "presented": "bogus"}),
    )
    .unwrap();
    assert_eq!(a["adjudication"], json!("superseded"));
    assert_eq!(
        call(&o, "token_revoke", json!({"repo": "r1"})).unwrap()["revoked"],
        json!(true)
    );
    let init = call(
        &o,
        "workspace_init",
        json!({"ws": "w1", "files": [{"path": "a.txt", "content": "hello"}]}),
    )
    .unwrap();
    assert_eq!(init["base"].as_str().unwrap().len(), 40);
}

#[test]
fn echoes_bounded_and_names_canonical() {
    let o = ports_organelle();
    let long = format!("{}\u{202e}\n", "x".repeat(5000));
    for (op, input) in [
        (long.as_str(), json!({})),
        ("token_for", json!({"repo": "r", long.clone(): 1})),
        ("workspace_init", json!({"ws": long.clone(), "files": []})),
    ] {
        let e = call(&o, op, input).unwrap_err();
        assert!(e.message.len() <= 200, "{}", e.message.len());
        assert!(!e.message.contains('\u{202e}'));
    }
    // Invisible/bidi-padded identities minted lookalike repos/workspaces.
    for bad in ["\u{200b}repo", "repo\u{202e}", "re\u{2028}po"] {
        assert!(
            call(&o, "token_for", json!({"repo": bad})).is_err(),
            "{bad:?}"
        );
    }
}

#[test]
fn schema_char_lengths_not_byte_lengths() {
    let o = ports_organelle();
    // Schema maxLength counts characters; handler counted bytes, so a
    // schema-valid 200-char name (400 bytes) was rejected.
    let repo = "é".repeat(200);
    assert!(call(&o, "token_for", json!({"repo": repo})).is_ok());
    // Same for file content: 600k chars / 1.2M bytes is schema-valid
    // (maxLength 1M chars) and inside the 10M total-byte budget.
    let content = "é".repeat(600_000);
    let init = call(
        &o,
        "workspace_init",
        json!({"ws": "wchars", "files": [{"path": "a.txt", "content": content}]}),
    );
    assert!(init.is_ok(), "{:?}", init.err());
}

#[test]
fn merge_gate_checks_claim_and_policy() {
    use wreck_protocol::{ChangeClaim, ChangeStatus, DecisionRecord, PolicyResult, Sha, Verdict};
    let key = [0x5au8; 32];
    let o = ports_organelle_with_key(key);
    let claim = ChangeClaim::propose(
        "chg-1",
        "agent-1",
        "task-1",
        Sha::new(&"a".repeat(40)).unwrap(),
        Sha::new(&"b".repeat(40)).unwrap(),
        "test",
    )
    .unwrap();
    let seal = |c: &ChangeClaim, pass: bool| {
        let mut rec = DecisionRecord::draft(
            c,
            Verdict::Accept,
            vec![],
            vec![],
            1,
            1,
            0,
            vec![],
            PolicyResult {
                pass,
                rule: "r".into(),
            },
            "GENESIS",
        )
        .unwrap();
        rec.seal(&key, "wreck-govern", "2026-12-26T00:00:00Z")
            .unwrap();
        serde_json::to_value(&rec).unwrap()
    };
    // Accept verdict with a FAILED policy still merged. (Wave96:
    // draft/seal now refuse to construct such a token at all, so the
    // gate is exercised with a forged token JSON.)
    let mut forged = seal(&claim, true);
    forged["policy"]["pass"] = json!(false);
    let e = call(
        &o,
        "workspace_merge",
        json!({"ws": "w1", "claim": serde_json::to_value(&claim).unwrap(),
               "verdict_token": forged}),
    )
    .unwrap_err();
    assert!(e.message.contains("policy"), "{}", e.message);
    // A Rejected claim carrying an Accept token still merged.
    let mut rejected = claim.clone();
    rejected.status = ChangeStatus::Rejected;
    let e = call(
        &o,
        "workspace_merge",
        json!({"ws": "w1", "claim": serde_json::to_value(&rejected).unwrap(),
               "verdict_token": seal(&rejected, true)}),
    )
    .unwrap_err();
    assert!(e.message.contains("status"), "{}", e.message);
    // Deserialized claim bypassed propose() validation entirely.
    let mut bad = serde_json::to_value(&claim).unwrap();
    bad["agent_id"] = json!(" padded ");
    bad["scope"] = json!([{"kind": "file", "path": "../evil"}]);
    let e = call(
        &o,
        "workspace_merge",
        json!({"ws": "w1", "claim": bad, "verdict_token": seal(&claim, true)}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("claim") && !e.message.contains("unknown workspace"),
        "{}",
        e.message
    );
}

#[test]
fn scope_values_validated_and_capped_first() {
    let o = ports_organelle();
    // Scope values were never validated: traversal paths, padded ids,
    // duplicates all reached the diff view.
    for scope in [
        json!([{"kind": "file", "path": "../evil"}]),
        json!([{"kind": "file", "path": "/abs"}]),
        json!([{"kind": "symbol", "name": " padded "}]),
        json!([{"kind": "contract", "id": ""}]),
        json!([{"kind": "file", "path": "a.txt"}, {"kind": "file", "path": "a.txt"}]),
    ] {
        let e = call(
            &o,
            "workspace_diff",
            json!({"ws": "w1", "fork": "f", "change_id": "chg-1", "scope": scope}),
        )
        .unwrap_err();
        assert!(e.message.contains("scope"), "{} -> {}", scope, e.message);
    }
    // Count cap fired only after cloning+parsing the whole array, so a
    // malformed tail masked the cap.
    let mut scope: Vec<Value> = (0..1000)
        .map(|i| json!({"kind": "symbol", "name": format!("s{i}")}))
        .collect();
    scope.push(json!({"kind": "bogus"}));
    let e = call(
        &o,
        "workspace_diff",
        json!({"ws": "w1", "fork": "f", "change_id": "chg-1", "scope": scope}),
    )
    .unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}

#[test]
fn token_prefix_not_leaked_and_repos_bounded() {
    let o = ports_organelle();
    let t = call(&o, "token_for", json!({"repo": "r1"})).unwrap();
    // First 8 chars of the live token plaintext were returned.
    assert!(t.get("token_prefix").is_none(), "{t}");
    // Distinct-repo flooding grew the custodian maps without bound.
    let o2 = ports_organelle();
    let mut last = Ok(json!(null));
    for i in 0..1025 {
        last = call(&o2, "token_for", json!({"repo": format!("repo-{i}")}));
    }
    assert!(last.is_err(), "1025th repo must hit the cap");
    // Already-tracked repos keep working at the cap.
    assert!(call(&o2, "token_for", json!({"repo": "repo-0"})).is_ok());
}
