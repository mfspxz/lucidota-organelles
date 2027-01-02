// Wave123: ref-evidence-gate (21 tests at wave start).
use organelle_host::{CallContext, Host};
use ref_evidence_gate::{classify_claim, gate_bound, organelle, ClaimClass};
use serde_json::{json, Value};
fn bound(claim: &str, status: &str) -> ref_evidence_gate::GateVerdict {
    gate_bound("c1", "golden path", "schema/3", claim, status, true)
}
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), "gate", input)
}
#[test]
fn valid_semantics_preserved() {
    assert!(bound("golden path regression gate passes", "VERIFIED").admitted);
    assert_eq!(
        classify_claim("the golden path is complete"),
        ClaimClass::BroadButScoped
    );
    assert!(bound("the golden path is complete", "PASS").admitted);
}
#[test]
fn empty_neutral_and_invisible_claims_blocked() {
    for claim in [
        "",
        "   ",
        "\u{200b}\u{2060}",
        "banana",
        "it works now",
        "claim\u{202e}text",
    ] {
        let v = bound(claim, "VERIFIED");
        assert!(!v.admitted, "claim {claim:?} admitted: {:?}", v.blockers);
    }
}
#[test]
fn partial_upgrade_and_padded_status_blocked() {
    for status in [
        "blocked",
        "in_progress",
        "scaffolded",
        "verified",
        "ready",
        "complete",
        " VERIFIED ",
        "VERIFIED\n",
    ] {
        let v = bound("golden path regression gate passes", status);
        assert!(!v.admitted, "status {status:?} admitted");
    }
}
#[test]
fn broad_myth_evasions_classified() {
    for claim in [
        "the system is 100% ready",
        "100% done",
        "production-ready everywhere",
        "the wh\u{200b}ole system works",
        "the whole\u{00a0}system works",
        "all  of it is finished",
    ] {
        assert_eq!(classify_claim(claim), ClaimClass::BroadMyth, "{claim:?}");
        assert!(!bound(claim, "PASS").admitted, "{claim:?} admitted");
    }
    // Scoped phrases survive whitespace/hyphen variation.
    assert_eq!(
        classify_claim("golden-path regression  gate passes"),
        ClaimClass::Scoped
    );
}
#[test]
fn binding_bidi_rejected_and_char_caps_are_chars() {
    for (id, scope, rev) in [
        ("c\u{202e}1", "golden path", "schema/3"),
        ("c1", "golden\u{2066}path", "schema/3"),
        ("c1", "golden path", "schema/\u{061c}3"),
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
    let scope = "é".repeat(3000);
    let v = gate_bound(
        "c1",
        &scope,
        "schema/3",
        "golden path regression gate passes",
        "VERIFIED",
        true,
    );
    assert!(
        v.admitted,
        "3000-char scope within maxLength refused: {:?}",
        v.blockers
    );
}
#[test]
fn organelle_input_errors_rejected_echo_masked_schema_bounded() {
    let good = json!({"claim":"golden path regression gate passes","status":"VERIFIED","claim_id":"c1","scope":"golden path","schema_revision":"schema/3","schema_recognized":true});
    let mut g = good.clone();
    g[format!("x\u{202e}{}", "y".repeat(200))] = json!(1);
    let e = call(g).unwrap_err();
    assert_eq!(e.code, "rejected", "{e:?}");
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
    let mut g = good.clone();
    g["claim"] = json!(123);
    assert_eq!(call(g).unwrap_err().code, "rejected");
    assert_eq!(call(json!([1])).unwrap_err().code, "rejected");
    // Schema minLength deliberately stays off: pinned wire path
    // expects empty bindings to reach gate_bound's named
    // missing_* blockers, not a host schema refusal.
    let m = organelle().manifest();
    let s = &m.contracts[0].input_schema;
    assert_eq!(s["properties"]["claim"]["maxLength"], json!(100000));
}
