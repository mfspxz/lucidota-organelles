use organelle_host::{CallContext, Host, Organelle};
use serde_json::{json, Value};
use std::sync::Arc;
use wreck_ports::ports_organelle;

fn call(
    o: &Arc<dyn Organelle>,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    o.handle(&CallContext::new("t", vec![]), &*h, op, input)
}

#[test]
fn valid_token_workspace_commit_preserved_wave162() {
    let o = ports_organelle();
    let t = call(&o, "token_for", json!({"repo": "r1"})).unwrap();
    assert!(t["len"].as_u64().unwrap() > 16);
    call(
        &o,
        "workspace_init",
        json!({"ws": "w1", "files": [{"path": "a.txt", "content": "hello"}]}),
    )
    .unwrap();
    call(&o, "workspace_fork", json!({"ws": "w1", "name": "chg-1"})).unwrap();
    let commit = call(
        &o,
        "workspace_commit",
        json!({"ws": "w1", "fork": "chg-1", "message": "change \u{2764}\u{fe0f}",
               "files": [{"path": "a.txt", "content": "hello world"}]}),
    )
    .unwrap();
    assert_eq!(commit["head"].as_str().unwrap().len(), 40);
}

#[test]
fn extended_invisibles_rejected_everywhere() {
    let o = ports_organelle();
    // U+E0100 minted lookalike repo/workspace identities and hid
    // in commit messages.
    assert!(call(&o, "token_for", json!({"repo": "r\u{e0100}"})).is_err());
    assert!(call(
        &o,
        "workspace_init",
        json!({"ws": "w\u{e0100}", "files": [{"path": "a.txt", "content": "x"}]})
    )
    .is_err());
    call(
        &o,
        "workspace_init",
        json!({"ws": "w1", "files": [{"path": "a.txt", "content": "hello"}]}),
    )
    .unwrap();
    call(&o, "workspace_fork", json!({"ws": "w1", "name": "chg-1"})).unwrap();
    assert!(
        call(
            &o,
            "workspace_commit",
            json!({"ws": "w1", "fork": "chg-1", "message": "change\u{e0100}",
                   "files": [{"path": "a.txt", "content": "y"}]})
        )
        .is_err(),
        "invisible commit message accepted"
    );
    let e = call(&o, "nope\u{e0100}", json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "op echo unmasked: {}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_shape_named() {
    let o = ports_organelle();
    let missing = call(&o, "token_for", json!({})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    for (op, input, shape) in [
        ("token_for", json!({"repo": null}), "null"),
        ("token_for", json!({"repo": 42}), "number"),
        ("workspace_init", json!({"ws": "w1", "files": null}), "null"),
        (
            "workspace_init",
            json!({"ws": "w1", "files": "a.txt"}),
            "string",
        ),
        (
            "workspace_merge",
            json!({"ws": "w1", "claim": null}),
            "null",
        ),
        (
            "token_adjudicate",
            json!({"repo": "r1", "presented": 42}),
            "number",
        ),
    ] {
        let e = call(&o, op, input.clone()).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{op} {input} shape {shape} not named: {}",
            e.message
        );
    }
}

#[test]
fn non_object_and_unknown_field_shape_named() {
    let o = ports_organelle();
    for (input, shape) in [
        (json!([]), "array"),
        (json!("x"), "string"),
        (json!(42), "number"),
    ] {
        let e = call(&o, "token_for", input.clone()).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{input} shape not named: {}",
            e.message
        );
    }
    let e = call(&o, "token_for", json!({"repo": "r1", "extra\u{e0100}": 42})).unwrap_err();
    assert!(
        e.message.contains("unknown field") && e.message.contains("number"),
        "unknown field shape not named: {}",
        e.message
    );
    assert!(
        !e.message.contains('\u{e0100}'),
        "echo unmasked: {}",
        e.message
    );
}

#[test]
fn malformed_fork_and_presented_token_rejected() {
    let o = ports_organelle();
    call(
        &o,
        "workspace_init",
        json!({"ws": "w1", "files": [{"path": "a.txt", "content": "hello"}]}),
    )
    .unwrap();
    // Malformed fork names were reported as unknown forks.
    for bad in ["-bad", "a..b", "HEAD", "a.lock", "a b"] {
        let e = call(
            &o,
            "workspace_commit",
            json!({"ws": "w1", "fork": bad, "message": "m",
                   "files": [{"path": "a.txt", "content": "y"}]}),
        )
        .unwrap_err();
        assert!(
            e.message.contains("invalid fork"),
            "fork {bad:?} not malformed-class: {}",
            e.message
        );
    }
    // Invisible/padded presented tokens adjudicated instead of
    // being rejected as malformed.
    for bad in [" bogus ", "bogus\u{e0100}", "bo gus"] {
        let e = call(
            &o,
            "token_adjudicate",
            json!({"repo": "r1", "presented": bad}),
        )
        .unwrap_err();
        assert!(
            e.message.contains("presented"),
            "presented {bad:?} not rejected: {}",
            e.message
        );
    }
}

#[test]
fn windows_hostile_paths_and_duplicate_dependencies_rejected() {
    let o = ports_organelle();
    // Colon/pipe/question segments break checkout and diff quoting
    // on Windows hosts; trailing-dot segments alias.
    for bad in ["a:b.txt", "a|b.txt", "a?b.txt", "dir./a.txt", "a\"b.txt"] {
        assert!(
            call(
                &o,
                "workspace_init",
                json!({"ws": "w1", "files": [{"path": bad, "content": "x"}]})
            )
            .is_err(),
            "path {bad:?} accepted"
        );
    }
    // Duplicate claim dependencies passed boundary validation and
    // reached the verdict-token gate.
    let claim = json!({
        "change_id": "chg-1", "agent_id": "agent-1", "task_id": "task-1",
        "base": "a".repeat(40), "head": "b".repeat(40), "intent": "test",
        "scope": [], "claims": [], "evidence": [],
        "dependencies": ["dep-1", "dep-1"], "status": "PROPOSED"
    });
    let e = call(&o, "workspace_merge", json!({"ws": "w1", "claim": claim})).unwrap_err();
    assert!(
        e.message.contains("claim invalid"),
        "duplicate dependencies not boundary-rejected: {}",
        e.message
    );
    // Manifest declares the strict handling.
    let m = serde_json::to_value(o.manifest()).unwrap();
    let desc = m["description"].as_str().unwrap_or("");
    assert!(
        desc.contains("strict invisible/missing-null-mistyped"),
        "manifest lacks strict declaration: {desc}"
    );
}
