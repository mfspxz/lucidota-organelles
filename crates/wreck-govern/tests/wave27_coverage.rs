use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    wreck_govern::govern_organelle_with_key([7u8; 32]).handle(
        &CallContext::new("t", vec!["wg.canon.write".into()]),
        &*h,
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
fn propose_and_validate_exact() {
    let out = call("propose", json!({"change_id":"chg-2","agent_id":"a1","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"do it"})).unwrap();
    assert_eq!(out["status"], json!("PROPOSED"));
    assert_eq!(out["scope"], json!([]));
    assert_eq!(
        call("validate_change_id", json!({"id":"chg-2"})).unwrap(),
        json!({"valid": true})
    );
    assert!(call("validate_change_id", json!({"id":"x"})).is_err());
}
#[test]
fn mistyped_optional_decide_fields_rejected_absent_defaults_kept() {
    // absent in_flight/merged/ts keep defaults (decided, not error)
    let ok = call("decide", json!({"claim":claim(),"view":view()})).unwrap();
    assert_eq!(ok["outcome"], json!("decided"));
    for extra in [
        json!({"in_flight":"x"}),
        json!({"merged":"x"}),
        json!({"merged":[1]}),
        json!({"ts":123}),
        json!({"ts":null}),
    ] {
        let mut i = json!({"claim":claim(),"view":view()});
        i.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(call("decide", i.clone()).is_err(), "{i}");
    }
}
#[test]
fn mistyped_classify_merged_rejected() {
    let base = json!({"a":view(),"b":view(),"policy":{"rules":[]}});
    assert!(call("classify", base.clone()).is_ok());
    let mut bad = base.clone();
    bad["merged"] = json!("chg-1");
    assert!(call("classify", bad).is_err());
    let mut bad2 = base;
    bad2["merged"] = json!([42]);
    assert!(call("classify", bad2).is_err());
}
#[test]
fn canon_insert_duplicate_and_invalid_rejected() {
    let h = Host::new();
    let org = wreck_govern::govern_organelle_with_key([7u8; 32]);
    let ctx = CallContext::new("t", vec!["wg.canon.write".into()]);
    let r = json!({"rule":{"id":"R-1","statement":"s","authority":"a","created":"2026-12-29","supersedes":null,"forbids_contract":null,"contract_file_patterns":[]}});
    assert!(org.handle(&ctx, &*h, "canon_insert", r.clone()).is_ok());
    assert!(
        org.handle(&ctx, &*h, "canon_insert", r).is_err(),
        "duplicate id must error, not overwrite"
    );
    let bad = json!({"rule":{"id":"","statement":"s","authority":"a","created":"2026-12-29"}});
    assert!(org.handle(&ctx, &*h, "canon_insert", bad).is_err());
    let got = org
        .handle(&ctx, &*h, "canon_get", json!({"id":"R-1"}))
        .unwrap();
    assert_eq!(got["rule"]["statement"], json!("s"));
    assert_eq!(
        org.handle(&ctx, &*h, "canon_get", json!({"id":"nope"}))
            .unwrap(),
        json!({"found": false})
    );
}
#[test]
fn huge_optional_arrays_rejected() {
    let merged: Vec<String> = (0..100_001).map(|i| i.to_string()).collect();
    assert!(call(
        "classify",
        json!({"a":view(),"b":view(),"policy":{"rules":[]},"merged":merged})
    )
    .is_err());
    let in_flight: Vec<Value> = (0..10_001).map(|_| view()).collect();
    assert!(call(
        "decide",
        json!({"claim":claim(),"view":view(),"in_flight":in_flight})
    )
    .is_err());
}
#[test]
fn empty_agent_or_task_rejected_unknown_op() {
    assert!(call("propose", json!({"change_id":"chg-2","agent_id":"","task_id":"t1","base":"a".repeat(40),"head":"b".repeat(40),"intent":"x"})).is_err());
    assert!(call("propose", json!({"change_id":"chg-2","agent_id":"a1","task_id":"","base":"a".repeat(40),"head":"b".repeat(40),"intent":"x"})).is_err());
    let e = call("nope", json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
