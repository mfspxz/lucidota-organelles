// Wave89: wreck-govern (15 tests at wave start).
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
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":[]}})
    )
    .is_ok());
    // absent ts/merged/in_flight defaults kept
    assert!(call("decide", json!({"claim":claim(),"view":view()})).is_ok());
}
#[test]
fn error_echoes_bounded() {
    let big = "x".repeat(5000);
    let e = call(&format!("op{big}"), json!({})).unwrap_err();
    assert!(e.message.len() <= 160, "op echo {}", e.message.len());
    let mut inp = json!({"id":"chg-1"});
    inp[format!("f{big}")] = json!(1);
    let e = call("validate_change_id", inp).unwrap_err();
    assert!(e.message.len() <= 160, "field echo {}", e.message.len());
    // deserialize error must not echo a huge invalid enum value whole
    let mut c = claim();
    c["status"] = json!(big);
    let e = call("decide", json!({"claim":c,"view":view()})).unwrap_err();
    assert!(
        e.message.len() <= 512,
        "deserialize echo {}",
        e.message.len()
    );
}
#[test]
fn invisible_padding_identities_rejected() {
    for (k, v) in [
        ("agent_id", "\u{feff}a1"),
        ("agent_id", "a1\u{200b}"),
        ("task_id", "\u{2060}t1"),
    ] {
        let mut p = json!({"change_id":"chg-2","agent_id":"a1","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"do it"});
        p[k] = json!(v);
        assert!(call("propose", p).is_err(), "{k}={v:?}");
    }
    assert!(call("canon_get", json!({"id":"\u{feff}R-1"})).is_err());
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":[]},"merged":["\u{feff}chg-1"]})
    )
    .is_err());
}
#[test]
fn ts_must_be_real_timestamp() {
    for ts in [
        "banana",
        "2026-13-29T00:00:00Z",
        "2026-12-29T25:00:00Z",
        "2026-02-30T00:00:00Z",
        "0000-01-01T00:00:00Z",
        "2026-12-29",
    ] {
        assert!(
            call("decide", json!({"claim":claim(),"view":view(),"ts":ts})).is_err(),
            "ts {ts}"
        );
    }
    assert!(call(
        "decide",
        json!({"claim":claim(),"view":view(),"ts":"2024-02-29T23:59:59Z"})
    )
    .is_ok());
    assert!(call(
        "decide",
        json!({"claim":claim(),"view":view(),"ts":"2026-12-29T00:00:00+01:00"})
    )
    .is_ok());
}
#[test]
fn nested_input_budget_before_clone() {
    // huge nested file list inside a view: refused by budget, not cloned/deserialized whole
    let mut v = view();
    v["files"] = json!((0..200_000)
        .map(|i| json!({"path":format!("f{i}"),"added":[],"removed":[]}))
        .collect::<Vec<_>>());
    let e = call("classify", json!({"a":v,"b":view(),"policy":{"rules":[]}})).unwrap_err();
    assert!(
        e.message.contains("budget") || e.message.contains("exceeds"),
        "{}",
        e.message
    );
    // huge rule statement refused by budget before clone
    let rule = json!({"id":"R-1","statement":"x".repeat(5_000_000),"authority":"a","created":"2026-12-29"});
    let e = call("canon_insert", json!({"rule":rule})).unwrap_err();
    assert!(
        e.message.contains("budget") || e.message.contains("exceeds"),
        "{}",
        e.message
    );
    // deeply nested junk inside claim scope
    let mut deep = json!(1);
    for _ in 0..200 {
        deep = json!([deep]);
    }
    let mut c = claim();
    c["scope"] = deep;
    assert!(call("decide", json!({"claim":c,"view":view()})).is_err());
}
#[test]
fn mistyped_optionals_not_masked_by_malformed_nested() {
    // merged mistyped + malformed view: error must name merged (scalars first)
    let e = call(
        "classify",
        json!({"a":{"change_id":123},"b":view(),"policy":{"rules":[]},"merged":"nope"}),
    )
    .unwrap_err();
    assert!(e.message.contains("merged"), "{}", e.message);
    let e = call(
        "decide",
        json!({"claim":{"change_id":123},"view":view(),"ts":123}),
    )
    .unwrap_err();
    assert!(e.message.contains("ts"), "{}", e.message);
    let e = call(
        "decide",
        json!({"claim":{"change_id":123},"view":view(),"merged":[123]}),
    )
    .unwrap_err();
    assert!(e.message.contains("merged"), "{}", e.message);
}
