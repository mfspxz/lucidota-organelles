//! Wave159 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use ref_model_call::validated::validate;
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_model_call::organelle().handle(
        &CallContext::new("t", vec!["model.call".into()]),
        &*h,
        op,
        input,
    )
}
#[test]
fn valid_semantics_preserved_wave159() {
    let out = call(
        "chat",
        json!({"messages":[{"role":"user","content":"hello"}]}),
    )
    .unwrap();
    assert_eq!(out["reply"], json!("stub-echo: hello"));
    assert_eq!(out["stub"], json!(true));
    let topics = vec!["rumour".to_string()];
    assert!(validate(
        r#"{"line":"Ferry is late.","topic":"rumour","confidence":0.7}"#,
        &topics,
        140
    )
    .is_ok());
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // Extended-invisible identities were admitted as distinct NPCs.
    for npc in [
        "marta\u{2800}",
        "marta\u{e0001}",
        "marta\u{2028}x",
        "marta\u{2065}",
    ] {
        let e = call("npc_line", json!({"npc_id": npc, "topic": "rumour"})).unwrap_err();
        assert_eq!(e.code, "rejected", "{npc:?}: {}", e.message);
    }
    let field = format!("admin\u{2800}{}", "x".repeat(200));
    let mut input = json!({"messages":[{"role":"user","content":"hi"}]});
    input[field] = json!(true);
    let e = call("chat", input).unwrap_err();
    assert!(!e.message.contains('\u{2800}'), "leaked {:?}", e.message);
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = call("chat", json!({})).unwrap_err().message;
    assert!(m.contains("messages") && m.contains("missing"), "{m}");
    let m = call("chat", json!({"messages": null})).unwrap_err().message;
    assert!(m.contains("messages") && m.contains("null"), "{m}");
    let m = call("chat", json!({"messages": "hi"})).unwrap_err().message;
    assert!(m.contains("messages") && m.contains("string"), "{m}");
    let m = call("npc_line", json!({"topic": "rumour"}))
        .unwrap_err()
        .message;
    assert!(m.contains("npc_id") && m.contains("missing"), "{m}");
    let m = call("npc_line", json!({"npc_id": null, "topic": "rumour"}))
        .unwrap_err()
        .message;
    assert!(m.contains("npc_id") && m.contains("null"), "{m}");
    let m = call("npc_line", json!({"npc_id": 42, "topic": "rumour"}))
        .unwrap_err()
        .message;
    assert!(m.contains("npc_id") && m.contains("number"), "{m}");
    let m = call(
        "chat",
        json!({"messages":[{"role":"user","content":"hi"}], "model": null}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("model") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_core_banned_evasion() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
    ] {
        let e = call("chat", v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
        assert_eq!(e.code, "rejected");
    }
    // Core: extended invisibles split banned patterns past the scan
    // and the validated line reached the caller carrying them.
    let topics = vec!["rumour".to_string()];
    for line in [
        "see java\u{2800}script:evil",
        "see ht\u{e0001}tps://evil",
        "see java\u{2065}script:evil",
        "ferry\u{2028}late",
    ] {
        let raw = json!({"line": line, "topic": "rumour", "confidence": 0.5}).to_string();
        assert!(validate(&raw, &topics, 140).is_err(), "admitted {line:?}");
    }
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_model_call::organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("external_effect"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "null", "Candidate"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_unknown_op_lookalike_not_accepted() {
    assert!(call(
        "chat\u{2800}",
        json!({"messages":[{"role":"user","content":"hi"}]})
    )
    .is_err());
    let e = call("npc_line\u{e0001}", json!({})).unwrap_err();
    assert!(!e.message.contains('\u{e0001}'), "{:?}", e.message);
    // Topic lookalike is not the allowed topic.
    assert!(call(
        "npc_line",
        json!({"npc_id":"marta","topic":"rumour\u{2800}"})
    )
    .is_err());
}
