// Wave123: wreck-govern (21 tests at wave start).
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
fn claim() -> Value {
    json!({"change_id":"chg-1","agent_id":"a1","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"x","scope":[],"claims":[],"evidence":[],"dependencies":[],"status":"PROPOSED"})
}
fn view() -> Value {
    json!({"change_id":"chg-1","files":[],"symbols":[],"invariants":[],"contracts":[],"dependencies":[]})
}
fn accept_claim() -> (Value, Value) {
    let c = json!({"change_id":"chg-9","agent_id":"agent-9","task_id":"t-1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"test","scope":[{"kind":"file","path":"a.txt"}],"claims":[{"id":"C1","statement":"safe","kind":"preserves_api"}],"evidence":[{"id":"C1-E1","kind":"test","reference":"C1: ran","digest":"sha256:abc"}],"dependencies":[],"status":"PROPOSED"});
    let v = json!({"change_id":"chg-9","files":[{"path":"a.txt","added":[[1,2]],"removed":[]}],"symbols":[],"invariants":[],"contracts":[],"dependencies":[]});
    (c, v)
}
#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        call(
            "decide",
            json!({"claim":claim(),"view":view(),"ts":"2026-12-29T00:00:00Z"})
        )
        .unwrap()["outcome"],
        json!("decided")
    );
    let (c, v) = accept_claim();
    let d = call(
        "decide",
        json!({"claim":c,"view":v,"ts":"2026-12-29T00:00:00Z"}),
    )
    .unwrap();
    assert_eq!(d["outcome"], json!("accept_pending"), "{d}");
    assert!(call("classify", json!({"a":view(),"b":view(),"policy":{"rules":[{"id":"R","forbidden_contract":"c.x","reason":"no","file_patterns":["src/x*"]}]}})).is_ok());
}
#[test]
fn bidi_identities_intent_and_echoes_rejected_masked() {
    let sha = "a".repeat(40);
    for (k, v) in [
        ("agent_id", "a\u{202e}1"),
        ("task_id", "\u{2066}t1"),
        ("intent", "fix\u{202e}evil"),
        ("intent", "fix\u{1b}[31m"),
    ] {
        let mut inp = json!({"change_id":"chg-1","agent_id":"a1","task_id":"t1","base":sha,"head":sha,"intent":"x"});
        inp[k] = json!(v);
        assert!(call("propose", inp).is_err(), "{k}={v:?} admitted");
    }
    let e = call(&format!("op\u{202e}{}", "y".repeat(200)), json!({})).unwrap_err();
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
    assert_eq!(e.code, "not_found");
}
#[test]
fn classify_policy_rules_validated() {
    for rule in [
        json!({"id":" ","forbidden_contract":"c.x","reason":"no","file_patterns":[]}),
        json!({"id":"R\u{202e}","forbidden_contract":"c.x","reason":"no","file_patterns":[]}),
        json!({"id":"R","forbidden_contract":" c.x","reason":"no","file_patterns":[]}),
        json!({"id":"R","forbidden_contract":"c.x","reason":"no\u{1b}[31m","file_patterns":[]}),
        json!({"id":"R","forbidden_contract":"c.x","reason":"no","file_patterns":["*"]}),
        json!({"id":"R","forbidden_contract":"c.x","reason":"no","file_patterns":["src/*x"]}),
    ] {
        assert!(
            call(
                "classify",
                json!({"a":view(),"b":view(),"policy":{"rules":[rule]}})
            )
            .is_err(),
            "policy rule admitted"
        );
    }
    // Duplicate rule id with different meaning is ambiguous authority.
    let rules = json!([
        {"id":"R","forbidden_contract":"c.x","reason":"no","file_patterns":[]},
        {"id":"R","forbidden_contract":"c.y","reason":"no","file_patterns":[]}
    ]);
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":rules}})
    )
    .is_err());
    let many: Vec<Value> = (0..1001)
        .map(|i| json!({"id":format!("R{i}"),"forbidden_contract":"c.x","reason":"no","file_patterns":[]}))
        .collect();
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":many}})
    )
    .is_err());
}
#[test]
fn manifest_schemas_declare_handler_bounds() {
    let m = wreck_govern::govern_organelle_with_key([7u8; 32]).manifest();
    let schema = |op: &str| {
        m.contracts
            .iter()
            .find(|c| c.op == op)
            .unwrap()
            .input_schema
            .clone()
    };
    assert_eq!(
        schema("classify")["properties"]["merged"]["maxItems"],
        json!(100000)
    );
    assert_eq!(
        schema("classify")["properties"]["policy"]["properties"]["rules"]["maxItems"],
        json!(1000)
    );
    assert_eq!(
        schema("decide")["properties"]["in_flight"]["maxItems"],
        json!(10000)
    );
    assert_eq!(
        schema("decide")["properties"]["merged"]["maxItems"],
        json!(100000)
    );
    assert_eq!(
        schema("propose")["properties"]["intent"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        schema("propose")["properties"]["agent_id"]["maxLength"],
        json!(256)
    );
    assert_eq!(
        schema("canon_get")["properties"]["id"]["maxLength"],
        json!(256)
    );
    assert_eq!(
        schema("validate_change_id")["properties"]["id"]["maxLength"],
        json!(256)
    );
    assert_eq!(
        schema("classify")["properties"]["a"]["properties"]["change_id"]["maxLength"],
        json!(256)
    );
}
#[test]
fn zero_seal_key_and_bad_input_codes() {
    let org = wreck_govern::govern_organelle_with_key([0u8; 32]);
    let e = org
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            "decide",
            json!({"claim":claim(),"view":view(),"ts":"2026-12-29T00:00:00Z"}),
        )
        .unwrap_err();
    assert!(e.message.contains("seal key"), "{e:?}");
    let e = call("validate_change_id", json!({"id": 123})).unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
    let e = call("propose", json!({"change_id":"chg-1"})).unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
}
#[test]
fn accept_pending_requires_timestamp() {
    let (c, v) = accept_claim();
    let r = call("decide", json!({"claim":c,"view":v}));
    assert!(
        r.is_err(),
        "sealed accept token minted with empty ts: {r:?}"
    );
}
