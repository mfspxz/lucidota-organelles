use ref_cockpit::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn metrics(cwe: i64, tce: i64, dok: i64, uok: i64, ema: i64) -> serde_json::Value {
    handle_op(
        "metrics",
        &json!({"claims_with_evidence": cwe, "total_claims_emitted": tce,
                "displayed_ok": dok, "unknown_displayed_as_ok": uok,
                "exports_missing_audit_step": ema}),
    )
    .unwrap()
}

#[test]
fn known_values_exact() {
    let out = metrics(3, 4, 8, 2, 5);
    approx(out["anti_slop_ratio"].as_f64().unwrap(), 0.75);
    approx(out["cockpit_honesty"].as_f64().unwrap(), 0.8);
    assert_eq!(out["audit_debt"], json!(5));
    let out = metrics(0, 4, 0, 3, 0);
    approx(out["anti_slop_ratio"].as_f64().unwrap(), 0.0);
    approx(out["cockpit_honesty"].as_f64().unwrap(), 0.0);
    assert_eq!(out["audit_debt"], json!(0));
}

#[test]
fn zero_denominators_defined_one() {
    // Upstream convention, preserved only for the consistent 0/0 case.
    let out = metrics(0, 0, 0, 0, 7);
    approx(out["anti_slop_ratio"].as_f64().unwrap(), 1.0);
    approx(out["cockpit_honesty"].as_f64().unwrap(), 1.0);
    assert_eq!(out["audit_debt"], json!(7));
    let out = metrics(4, 4, 3, 0, 0);
    approx(out["anti_slop_ratio"].as_f64().unwrap(), 1.0);
    approx(out["cockpit_honesty"].as_f64().unwrap(), 1.0);
}

#[test]
fn malformed_rejected() {
    for bad in [
        json!({"total_claims_emitted": 4, "displayed_ok": 1,
               "unknown_displayed_as_ok": 1, "exports_missing_audit_step": 0}),
        json!({"claims_with_evidence": 1.5, "total_claims_emitted": 4,
               "displayed_ok": 1, "unknown_displayed_as_ok": 1,
               "exports_missing_audit_step": 0}),
        json!({"claims_with_evidence": "3", "total_claims_emitted": 4,
               "displayed_ok": 1, "unknown_displayed_as_ok": 1,
               "exports_missing_audit_step": 0}),
        json!({"claims_with_evidence": true, "total_claims_emitted": 4,
               "displayed_ok": 1, "unknown_displayed_as_ok": 1,
               "exports_missing_audit_step": 0}),
        json!({}),
    ] {
        assert!(handle_op("metrics", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("bogus", &json!({})).is_err());
}

#[test]
fn negative_and_inconsistent_counts_rejected() {
    // Clamps/max(0) must not launder negative or impossible counts into
    // clean-looking ratios.
    for (cwe, tce, dok, uok, ema) in [
        (-1, 4, 1, 1, 0),
        (1, -4, 1, 1, 0),
        (5, 4, 1, 1, 0), // more evidenced than emitted
        (1, 0, 1, 1, 0), // evidenced but none emitted
        (1, 4, -1, 1, 0),
        (1, 4, 1, -1, 0),
        (1, 4, 1, 1, -5),
    ] {
        let v = json!({"claims_with_evidence": cwe, "total_claims_emitted": tce,
                       "displayed_ok": dok, "unknown_displayed_as_ok": uok,
                       "exports_missing_audit_step": ema});
        assert!(handle_op("metrics", &v).is_err(), "{v}");
    }
}

#[test]
fn huge_counts_no_overflow() {
    // dok+uok as i64 overflows (panic in debug); ratio must stay exact.
    let out = metrics(i64::MAX, i64::MAX, i64::MAX, i64::MAX, i64::MAX);
    approx(out["anti_slop_ratio"].as_f64().unwrap(), 1.0);
    approx(out["cockpit_honesty"].as_f64().unwrap(), 0.5);
    // audit_debt is an exact count, not an f64 approximation of it.
    assert_eq!(out["audit_debt"], json!(i64::MAX));
}

#[test]
fn honesty_and_ratio_monotone() {
    let a = metrics(1, 4, 1, 3, 0);
    let b = metrics(2, 4, 3, 1, 0);
    assert!(b["anti_slop_ratio"].as_f64().unwrap() > a["anti_slop_ratio"].as_f64().unwrap());
    assert!(b["cockpit_honesty"].as_f64().unwrap() > a["cockpit_honesty"].as_f64().unwrap());
    approx(a["cockpit_honesty"].as_f64().unwrap(), 0.25);
    approx(b["anti_slop_ratio"].as_f64().unwrap(), 0.5);
}
