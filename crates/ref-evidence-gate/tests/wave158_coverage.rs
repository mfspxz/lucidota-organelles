//! Wave158 coverage (HOLD Jan1).
use organelle_host::{CallContext, Host};
use ref_evidence_gate::{classify_claim, gate_bound, organelle, ClaimClass};
use serde_json::{json, Value};
fn bound(claim: &str, status: &str) -> ref_evidence_gate::GateVerdict {
    gate_bound("c1", "golden path", "schema/3", claim, status, true)
}
fn call(input: Value) -> Result<Value, organelle_host::OrganelleError> {
    organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), "gate", input)
}
fn good() -> Value {
    json!({"claim":"golden path regression gate passes","status":"VERIFIED","claim_id":"c1","scope":"golden path","schema_revision":"schema/3","schema_recognized":true})
}
#[test]
fn valid_semantics_preserved_wave158() {
    assert!(bound("golden path regression gate passes", "VERIFIED").admitted);
    assert_eq!(
        classify_claim("the golden path is complete"),
        ClaimClass::BroadButScoped
    );
    assert!(call(good()).unwrap()["admitted"] == json!(true));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // Binding identities with extended invisibles refused.
    let v = gate_bound(
        "c1\u{e0100}",
        "golden path",
        "schema/3",
        "golden path regression gate passes",
        "VERIFIED",
        true,
    );
    assert!(
        !v.admitted && v.blockers.iter().any(|b| b == "invalid_claim_id"),
        "{:?}",
        v.blockers
    );
    // Status echo masks extended invisibles, marks truncation.
    let v = bound(
        "golden path regression gate passes",
        &format!("WAT\u{e0100}\u{3164}{}", "y".repeat(100)),
    );
    let b = v.blockers.join(" ");
    assert!(
        !b.contains('\u{e0100}') && !b.contains('\u{3164}'),
        "leaked {b:?}"
    );
    assert!(b.contains('\u{2026}'), "no marker {b}");
    // Unknown-field echo masked.
    let mut inp = good();
    inp["bogus\u{e0100}"] = json!(1);
    let m = call(inp).unwrap_err().message;
    assert!(!m.contains('\u{e0100}'), "{m:?}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let mut inp = good();
    inp.as_object_mut().unwrap().remove("claim");
    let m = call(inp).unwrap_err().message;
    assert!(m.contains("claim") && m.contains("missing"), "{m}");
    let mut inp = good();
    inp["claim"] = json!(null);
    let m = call(inp).unwrap_err().message;
    assert!(m.contains("claim") && m.contains("null"), "{m}");
    let mut inp = good();
    inp["status"] = json!(1);
    let m = call(inp).unwrap_err().message;
    assert!(m.contains("status") && m.contains("number"), "{m}");
    let mut inp = good();
    inp["schema_recognized"] = json!(null);
    let m = call(inp).unwrap_err().message;
    assert!(m.contains("schema_recognized") && m.contains("null"), "{m}");
    let mut inp = good();
    inp["schema_recognized"] = json!("yes");
    let m = call(inp).unwrap_err().message;
    assert!(
        m.contains("schema_recognized") && m.contains("string"),
        "{m}"
    );
}
#[test]
fn non_object_and_core_claim_evasion() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
    ] {
        let m = call(v).unwrap_err().message;
        assert!(m.contains("object") && m.contains(word), "{word}: {m}");
    }
    // Core: extended-invisible / fullwidth insertions evaded the
    // broad-myth patterns, so broad+scoped read as merely scoped.
    assert_eq!(
        classify_claim("the wh\u{e0100}ole system works"),
        ClaimClass::BroadMyth
    );
    assert_eq!(
        classify_claim("the wh\u{3164}ole golden path works"),
        ClaimClass::BroadButScoped
    );
    assert_eq!(
        classify_claim("the ｗｈｏｌｅ system works"),
        ClaimClass::BroadMyth
    );
    assert!(!bound("the wh\u{e0100}ole system is production ready", "VERIFIED").admitted);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(organelle().manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "blockers"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn defect_empty_extended_invisible_claim_blocked() {
    let v = bound("\u{e0100}\u{3164}\u{2800}", "VERIFIED");
    assert!(
        !v.admitted && v.blockers.iter().any(|b| b == "empty_claim"),
        "{:?}",
        v.blockers
    );
}
