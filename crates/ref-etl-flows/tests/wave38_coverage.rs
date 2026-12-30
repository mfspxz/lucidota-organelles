use ref_etl_flows::handle_op;
use serde_json::json;

#[test]
fn unknown_op_not_found_before_parsing() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("nope", &json!({"checks": "junk"})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "accounting",
        &json!({"items_in": 1, "outcomes": 1, "unchanged_skipped": 0, "extra": 1})
    )
    .is_err());
    assert!(handle_op(
        "guard_verdict",
        &json!({"checks": [{"status": "Passed"}], "extra": 1})
    )
    .is_err());
    assert!(handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Passed"}], "extra": 1})
    )
    .is_err());
    assert!(handle_op("accounting", &json!([1])).is_err());
    assert!(handle_op("guard_verdict", &json!("x")).is_err());
    assert!(handle_op("harness_verdict", &json!(null)).is_err());
}

#[test]
fn caps_enforced() {
    let checks: Vec<_> = (0..100_001).map(|_| json!({"status": "Passed"})).collect();
    assert!(handle_op("guard_verdict", &json!({"checks": checks})).is_err());
    let suites: Vec<_> = (0..100_001).map(|_| json!({"status": "Passed"})).collect();
    assert!(handle_op("harness_verdict", &json!({"suites": suites})).is_err());
}

#[test]
fn malformed_elements_rejected() {
    assert!(handle_op("guard_verdict", &json!({"checks": [7]})).is_err());
    assert!(handle_op("guard_verdict", &json!({"checks": [{"status": " Passed"}]})).is_err());
    // Fabricated is a harness status, not a guard status.
    assert!(handle_op(
        "guard_verdict",
        &json!({"checks": [{"status": "Fabricated"}]})
    )
    .is_err());
    assert!(handle_op("harness_verdict", &json!({"suites": ["Passed"]})).is_err());
    assert!(handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Passed", "gating": "yes"}]})
    )
    .is_err());
    assert!(handle_op(
        "accounting",
        &json!({"items_in": -1, "outcomes": 0, "unchanged_skipped": 0})
    )
    .is_err());
    assert!(handle_op(
        "accounting",
        &json!({"items_in": 1.5, "outcomes": 1, "unchanged_skipped": 0})
    )
    .is_err());
}

#[test]
fn exact_values() {
    let out = handle_op(
        "guard_verdict",
        &json!({"checks": [
        {"status": "Passed", "name": "a"}, {"status": "Stub", "name": "b"}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], json!("Incomplete"));
    assert_eq!(out["gaps"][0]["name"], json!("b"));
    assert_eq!(out["failed"], json!([]));
    let out = handle_op(
        "guard_verdict",
        &json!({"checks": [
        {"status": "Failed"}, {"status": "Unavailable"}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], json!("Fail"));
    let out = handle_op(
        "harness_verdict",
        &json!({"suites": [
        {"status": "Failed", "gating": true}, {"status": "Fabricated"}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], json!("Blocked"));
    assert_eq!(out["gating_failures"].as_array().unwrap().len(), 1);
    assert_eq!(out["gaps"].as_array().unwrap().len(), 1);
    // u64-max accounting without overflow.
    let out = handle_op(
        "accounting",
        &json!({"items_in": 18446744073709551615u64,
        "outcomes": 18446744073709551615u64, "unchanged_skipped": 0}),
    )
    .unwrap();
    assert_eq!(out["holds"], json!(true));
    let out = handle_op(
        "accounting",
        &json!({"items_in": 3, "outcomes": 2, "unchanged_skipped": 2}),
    )
    .unwrap();
    assert_eq!(out["holds"], json!(false));
    assert_eq!(out["published"], json!(2));
}

#[test]
fn defaults_preserved() {
    // Absent gating = false: non-gating failure alone still releases;
    // Unavailable is not a harness gap (only Stub/Simulated/Fabricated).
    let out = handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Failed"}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], json!("Released"));
    let out = handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Unavailable"}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], json!("Released"));
    let out = handle_op(
        "guard_verdict",
        &json!({"checks": [{"status": "Passed", "detail": {"x": 1}}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], json!("Pass"));
}
