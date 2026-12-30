use ref_cockpit::handle_op;
use serde_json::json;
fn m(v: serde_json::Value) -> serde_json::Value {
    handle_op("metrics", &v).unwrap()
}
#[test]
fn exact_values() {
    let o = m(
        json!({"claims_with_evidence":1,"total_claims_emitted":3,"displayed_ok":1,"unknown_displayed_as_ok":3,"exports_missing_audit_step":2}),
    );
    assert!((o["anti_slop_ratio"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-15);
    assert_eq!(o["cockpit_honesty"].as_f64().unwrap(), 0.25);
    assert_eq!(o["audit_debt"], json!(2));
}
#[test]
fn u64_counts_above_i64_max_accepted_exact() {
    let big = u64::MAX;
    let o = m(
        json!({"claims_with_evidence":big,"total_claims_emitted":big,"displayed_ok":big,"unknown_displayed_as_ok":big,"exports_missing_audit_step":big}),
    );
    assert_eq!(o["anti_slop_ratio"].as_f64().unwrap(), 1.0);
    assert_eq!(o["cockpit_honesty"].as_f64().unwrap(), 0.5);
    assert_eq!(o["audit_debt"], json!(big));
}
#[test]
fn ratio_below_one_not_saturated_to_one() {
    // 2^53/(2^53+1) < 1; f64 division rounds both sides to 2^53.
    let a = 1u64 << 53;
    let o = m(
        json!({"claims_with_evidence":a,"total_claims_emitted":a+1,"displayed_ok":a,"unknown_displayed_as_ok":1,"exports_missing_audit_step":0}),
    );
    assert!(o["anti_slop_ratio"].as_f64().unwrap() < 1.0, "{}", o);
    assert!(o["cockpit_honesty"].as_f64().unwrap() < 1.0, "{}", o);
    assert_eq!(o["anti_slop_ratio"].as_f64().unwrap(), 1.0 - 2f64.powi(-53));
}
#[test]
fn unknown_field_rejected_not_ignored() {
    assert!(handle_op("metrics",&json!({"claims_with_evidence":1,"total_claims_emitted":2,"displayed_ok":1,"unknown_displayed_as_ok":1,"exports_missing_audit_step":0,"claim_with_evidence":2})).is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    assert_eq!(
        handle_op("bogus", &json!({})).unwrap_err().code,
        "not_found"
    );
    for bad in [json!([]), json!("x"), json!(null), json!(3)] {
        assert!(handle_op("metrics", &bad).is_err());
    }
}
#[test]
fn inconsistent_u64_and_negative_rejected() {
    assert!(handle_op("metrics",&json!({"claims_with_evidence":u64::MAX,"total_claims_emitted":1,"displayed_ok":0,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0})).is_err());
    assert!(handle_op("metrics",&json!({"claims_with_evidence":-1,"total_claims_emitted":1,"displayed_ok":0,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0})).is_err());
    assert!(handle_op("metrics",&json!({"claims_with_evidence":1.0,"total_claims_emitted":2,"displayed_ok":0,"unknown_displayed_as_ok":0,"exports_missing_audit_step":0})).is_err());
}
