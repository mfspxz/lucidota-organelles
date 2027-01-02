//! Wave158 coverage (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    wreck_govern::govern_organelle_with_key([7u8; 32]).handle(
        &CallContext::new("t", vec!["wg.canon.write".into()]),
        &*Host::new(),
        op,
        input,
    )
}
fn propose() -> Value {
    json!({"change_id":"chg-1","agent_id":"a1","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"x"})
}
#[test]
fn valid_semantics_preserved_wave158() {
    assert_eq!(
        call("propose", propose()).unwrap()["status"],
        json!("PROPOSED")
    );
    assert_eq!(
        call("validate_change_id", json!({"id":"chg-1"})).unwrap()["valid"],
        json!(true)
    );
    assert!(call("canon_active", json!({})).is_ok());
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let mut inp = propose();
    inp["agent_id"] = json!("a1\u{e0100}");
    assert!(call("propose", inp).is_err());
    let mut inp = propose();
    inp["intent"] = json!("fix\u{3164}evil");
    assert!(call("propose", inp).is_err());
    let e = call(&format!("op\u{e0100}{}", "y".repeat(200)), json!({})).unwrap_err();
    assert!(!e.message.contains('\u{e0100}'), "{:?}", e.message);
    assert!(e.message.contains('\u{2026}'), "no marker {:?}", e.message);
    // Canon id with extended invisible refused on get.
    assert!(call("canon_get", json!({"id":"R\u{2800}"})).is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    let mut inp = propose();
    inp.as_object_mut().unwrap().remove("intent");
    let m = call("propose", inp).unwrap_err().message;
    assert!(m.contains("intent") && m.contains("missing"), "{m}");
    let mut inp = propose();
    inp["intent"] = json!(null);
    let m = call("propose", inp).unwrap_err().message;
    assert!(m.contains("intent") && m.contains("null"), "{m}");
    let mut inp = propose();
    inp["agent_id"] = json!(1);
    let m = call("propose", inp).unwrap_err().message;
    assert!(m.contains("agent_id") && m.contains("number"), "{m}");
    // Present-null optionals distinct from absent defaults.
    let claim = json!({"change_id":"chg-1","agent_id":"a1","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"x","scope":[],"claims":[],"evidence":[],"dependencies":[],"status":"PROPOSED"});
    let view = json!({"change_id":"chg-1","files":[],"symbols":[],"invariants":[],"contracts":[],"dependencies":[]});
    let m = call(
        "decide",
        json!({"claim":claim.clone(),"view":view.clone(),"merged":null}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("merged") && m.contains("null"), "{m}");
    let m = call("decide", json!({"claim":claim,"view":view,"ts":null}))
        .unwrap_err()
        .message;
    assert!(m.contains("ts") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_core_intent_cap_and_rejected_codes() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
    ] {
        let m = call("propose", v).unwrap_err().message;
        assert!(m.contains("object") && m.contains(word), "{word}: {m}");
    }
    // Core: schema declared intent maxLength 100000 but the protocol
    // caps intent at 4096 — schema-valid proposals failed as
    // organelle failures. Schema now declares 4096; bad caller
    // input is rejected, not failed.
    let mut inp = propose();
    inp["intent"] = json!("x".repeat(5000));
    let e = call("propose", inp).unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
    let mut inp = propose();
    inp["base"] = json!("not-a-sha");
    let e = call("propose", inp).unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
    let e = call("validate_change_id", json!({"id":"../../x"})).unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
    // Byte cap: multibyte intent within 4096 bytes admitted,
    // beyond it refused as rejected (schema maxLength is chars,
    // protocol bound is bytes — description declares bytes).
    let mut inp = propose();
    inp["intent"] = json!("é".repeat(2000));
    assert!(call("propose", inp).is_ok());
    let mut inp = propose();
    inp["intent"] = json!("é".repeat(4000));
    assert_eq!(call("propose", inp).unwrap_err().code, "rejected");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let org = wreck_govern::govern_organelle_with_key([7u8; 32]);
    let m = serde_json::to_value(org.manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let want = if c["op"] == json!("canon_insert") {
            "write"
        } else {
            "read_only"
        };
        assert_eq!(c["mutation_class"], json!(want), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    // Static manifest matches Rust exactly.
    let txt = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/wreck-govern.manifest.json"
    ))
    .unwrap();
    let v: Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(m, v);
    let propose_schema = &m["contracts"][0]["input_schema"];
    assert_eq!(
        propose_schema["properties"]["intent"]["maxLength"],
        json!(4096)
    );
}
#[test]
fn defect_canon_insert_omitted_optionals() {
    // Rule schema requires only id/statement/authority/created;
    // omitted supersedes/forbids_contract insert (guard semantics).
    let org = wreck_govern::govern_organelle_with_key([7u8; 32]);
    let ctx = CallContext::new("t", vec!["wg.canon.write".into()]);
    let out = org
        .handle(
            &ctx,
            &*Host::new(),
            "canon_insert",
            json!({"rule":{"id":"R-158","statement":"s","authority":"a","created":"2026-12-29"}}),
        )
        .unwrap();
    assert_eq!(out["inserted"], json!("R-158"));
    assert_eq!(
        org.handle(&ctx, &*Host::new(), "canon_get", json!({"id":"R-158"}))
            .unwrap()["found"],
        json!(true)
    );
    // Core: "src/*" bounded prefix — matcher honors it, classify
    // refused it; "*" alone stays refused.
    let view = json!({"change_id":"chg-1","files":[],"symbols":[],"invariants":[],"contracts":[],"dependencies":[]});
    assert!(call(
        "classify",
        json!({"a":view.clone(),"b":view.clone(),"policy":{"rules":[{"id":"R","forbidden_contract":"c.x","reason":"no","file_patterns":["src/*"]}]}})
    )
    .is_ok());
    assert!(call(
        "classify",
        json!({"a":view.clone(),"b":view,"policy":{"rules":[{"id":"R","forbidden_contract":"c.x","reason":"no","file_patterns":["*"]}]}})
    )
    .is_err());
}
