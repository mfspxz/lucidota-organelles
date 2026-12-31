// Wave89: ref-evidence-gate (15 tests at wave start).
use organelle_host::{CallContext, Host};
use ref_evidence_gate::{gate_bound, organelle};
use serde_json::{json, Value};
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), "gate", input)
}
fn good() -> Value {
    json!({"claim":"golden path regression gate passes","status":"VERIFIED",
           "claim_id":"c1","scope":"golden path","schema_revision":"schema/3","schema_recognized":true})
}
#[test]
fn valid_semantics_preserved() {
    let out = call(good()).unwrap();
    assert_eq!(out["admitted"], json!(true), "{out}");
    // absent schema_recognized stays fail-closed (not recognized)
    let mut g = good();
    g.as_object_mut().unwrap().remove("schema_recognized");
    assert_eq!(call(g).unwrap()["admitted"], json!(false));
    assert!(
        gate_bound(
            "c1",
            "golden path",
            "schema/3",
            "golden path regression gate passes",
            "VERIFIED",
            true
        )
        .admitted
    );
}
#[test]
fn manifest_schema_closed_with_bounds() {
    let m = organelle().manifest();
    let s = &m.contracts[0].input_schema;
    assert_eq!(s["additionalProperties"], json!(false), "{s}");
    assert_eq!(s["properties"]["claim"]["maxLength"], json!(100_000));
    assert_eq!(s["properties"]["status"]["maxLength"], json!(256));
}
#[test]
fn unknown_and_mistyped_fields_rejected_not_defaulted() {
    let mut g = good();
    g["admin"] = json!(true);
    assert!(call(g).is_err(), "unknown field silently ignored");
    let mut g = good();
    g["claim"] = json!(123);
    assert!(
        call(g).is_err(),
        "mistyped claim silently defaulted to empty"
    );
    let mut g = good();
    g["status"] = json!(null);
    assert!(call(g).is_err(), "mistyped status silently defaulted");
    let mut g = good();
    g["schema_recognized"] = json!("yes");
    assert!(
        call(g).is_err(),
        "mistyped schema_recognized silently defaulted"
    );
    let mut g = good();
    g.as_object_mut().unwrap().remove("claim_id");
    assert!(
        call(g).is_err(),
        "missing required claim_id silently defaulted"
    );
    assert!(
        call(json!(["not", "object"])).is_err(),
        "non-object input silently defaulted"
    );
    assert!(call(json!(null)).is_err());
}
#[test]
fn binding_identities_canonical() {
    for (id, scope, rev) in [
        (" c1", "golden path", "schema/3"),
        ("c1 ", "golden path", "schema/3"),
        ("\u{feff}c1", "golden path", "schema/3"),
        ("c1", "golden\u{0}path", "schema/3"),
        ("c1", "golden path", "schema/3\u{200b}"),
        ("c1", "golden path", "schema/\u{1b}3"),
    ] {
        let v = gate_bound(
            id,
            scope,
            rev,
            "golden path regression gate passes",
            "VERIFIED",
            true,
        );
        assert!(!v.admitted, "{id:?} {scope:?} {rev:?} admitted");
    }
    let big = "x".repeat(100_000);
    assert!(
        !gate_bound(
            &big,
            "golden path",
            "schema/3",
            "golden path regression gate passes",
            "VERIFIED",
            true
        )
        .admitted
    );
}
#[test]
fn oversized_claim_and_status_blocked_and_echo_bounded() {
    let big_claim = "golden path ".repeat(20_000);
    let v = gate_bound(
        "c1",
        "golden path",
        "schema/3",
        &big_claim,
        "VERIFIED",
        true,
    );
    assert!(!v.admitted, "oversized claim admitted");
    let big_status = "x".repeat(100_000);
    let v = gate_bound(
        "c1",
        "golden path",
        "schema/3",
        "golden path regression gate passes",
        &big_status,
        true,
    );
    assert!(!v.admitted);
    assert!(
        v.blockers.iter().all(|b| b.len() <= 128),
        "blocker echo unbounded: {:?}",
        v.blockers.iter().map(|b| b.len()).collect::<Vec<_>>()
    );
    let v = gate_bound(
        "c1",
        "golden path",
        "schema/3",
        "golden path regression gate passes",
        "bad\u{1b}[31mstatus",
        true,
    );
    assert!(
        v.blockers.iter().all(|b| !b.contains('\u{1b}')),
        "{:?}",
        v.blockers
    );
}
#[test]
fn unknown_op_echo_bounded() {
    let big = "x".repeat(5000);
    let e = organelle()
        .handle(
            &CallContext::new("t", vec![]),
            &*Host::new(),
            &format!("op{big}\u{1b}"),
            json!({}),
        )
        .unwrap_err();
    assert!(e.message.len() <= 128, "op echo {}", e.message.len());
    assert!(!e.message.contains('\u{1b}'));
    assert_eq!(e.code, "not_found");
}
