// Wave122: ref-time-oracle (21 tests at wave start).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};

fn direct(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_time_oracle::organelle().handle(&CallContext::new("t", vec![]), &*Host::new(), op, input)
}

#[test]
fn valid_semantics_preserved() {
    let out = direct("now", json!({})).unwrap();
    assert!(out["utc_iso"].as_str().unwrap().ends_with('Z'));
    assert!(out["unix_secs"].as_u64().unwrap() > 1_700_000_000);
    let tick = direct("tick", json!({})).unwrap();
    assert!(tick["monotonic_nanos"].is_u64());
}

#[test]
fn defect_echo_invisible_lookalikes_and_unmarked_truncation() {
    // bounded() masked only controls: bidi/invisible lookalikes in
    // unknown field/op names were echoed raw, and truncation at
    // 64 chars was unmarked (a truncated name reads as exact).
    let mut input = json!({});
    input["f\u{202e}ield\u{200b}"] = json!(1);
    let e = direct("now", input).unwrap_err();
    assert!(
        !e.message.contains('\u{202e}') && !e.message.contains('\u{200b}'),
        "invisible echo: {:?}",
        e.message
    );
    let e = direct(&format!("op\u{2066}{}", "x".repeat(100)), json!({})).unwrap_err();
    assert!(!e.message.contains('\u{2066}'), "bidi isolate echo");
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {:?}",
        e.message
    );
}

#[test]
fn defect_input_errors_failed_not_rejected() {
    // Direct-handle input errors (unknown field, non-object) are
    // schema-class rejections, as in sibling organelles; they
    // were reported as "failed", which receipts/verdicts treat as
    // an organelle failure rather than bad input.
    let mut input = json!({});
    input["extra"] = json!(1);
    assert_eq!(direct("now", input).unwrap_err().code, "rejected");
    assert_eq!(direct("tick", json!([])).unwrap_err().code, "rejected");
    assert_eq!(direct("now", json!(null)).unwrap_err().code, "rejected");
    // Unknown op stays not_found.
    assert_eq!(direct("nope", json!({})).unwrap_err().code, "not_found");
}

#[test]
fn defect_contract_descriptions_omit_output_shape() {
    // The contracts declared no output shape anywhere a caller
    // could read it: descriptions must name the exact fields
    // each op returns.
    let m = ref_time_oracle::organelle().manifest();
    let now = m.contracts.iter().find(|c| c.op == "now").unwrap();
    assert!(
        now.description.contains("utc_iso") && now.description.contains("unix_secs"),
        "now description: {}",
        now.description
    );
    let tick = m.contracts.iter().find(|c| c.op == "tick").unwrap();
    assert!(
        tick.description.contains("monotonic_nanos"),
        "tick description: {}",
        tick.description
    );
}

#[test]
fn guard_now_iso_exact_shape_and_consistency() {
    // Guard: utc_iso is exactly YYYY-MM-DDTHH:MM:SS.ffffffZ and
    // agrees with unix_secs (single clock read). The pre-epoch
    // clock path now errors instead of fabricating the epoch;
    // that branch is not reachable from a test without setting
    // the system clock, so it is guarded here only by the valid
    // path staying exact.
    for _ in 0..20 {
        let out = direct("now", json!({})).unwrap();
        let iso = out["utc_iso"].as_str().unwrap();
        assert_eq!(iso.len(), 27, "iso shape: {iso}");
        assert_eq!(&iso[4..5], "-");
        assert_eq!(&iso[10..11], "T");
        assert_eq!(&iso[19..20], ".");
        assert!(iso.ends_with('Z'));
        let unix = out["unix_secs"].as_u64().unwrap();
        let iso_secs: u64 = iso[17..19].parse().unwrap();
        assert_eq!(iso_secs, unix % 60, "iso {iso} vs unix {unix}");
    }
}

#[test]
fn guard_tick_monotonic_and_exact_keys() {
    // Guard: tick never goes backwards within one organelle
    // instance and both ops return exactly their declared keys.
    // (monotonic_nanos saturation at u64::MAX is likewise not
    // reachable in a test; the cast is saturating in code.)
    let org = ref_time_oracle::organelle();
    let host = Host::new();
    let ctx = CallContext::new("t", vec![]);
    let mut prev = 0u64;
    for _ in 0..20 {
        let out = org.handle(&ctx, &*host, "tick", json!({})).unwrap();
        let keys: Vec<&String> = out.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["monotonic_nanos"]);
        let now = out["monotonic_nanos"].as_u64().unwrap();
        assert!(now >= prev);
        prev = now;
    }
    let out = direct("now", json!({})).unwrap();
    let mut keys: Vec<&String> = out.as_object().unwrap().keys().collect();
    keys.sort();
    assert_eq!(keys, vec!["unix_secs", "utc_iso"]);
}
