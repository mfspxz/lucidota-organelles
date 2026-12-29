use ref_etl_flows::handle_op;
use serde_json::json;

#[test]
fn accounting_exact() {
    let out = handle_op(
        "accounting",
        &json!({"items_in": 10, "outcomes": 7, "unchanged_skipped": 3}),
    )
    .unwrap();
    assert_eq!(out["holds"], json!(true));
    assert_eq!(out["items_in"], json!(10));
    assert_eq!(out["published"], json!(7));
    assert_eq!(out["unchanged_skipped"], json!(3));
    let broken = handle_op(
        "accounting",
        &json!({"items_in": 10, "outcomes": 7, "unchanged_skipped": 2}),
    )
    .unwrap();
    assert_eq!(broken["holds"], json!(false));
    let zero = handle_op(
        "accounting",
        &json!({"items_in": 0, "outcomes": 0, "unchanged_skipped": 0}),
    )
    .unwrap();
    assert_eq!(zero["holds"], json!(true));
}

#[test]
fn guard_verdict_exact() {
    let pass = handle_op(
        "guard_verdict",
        &json!({"checks": [{"status": "Passed"}, {"status": "Passed"}]}),
    )
    .unwrap();
    assert_eq!(pass["verdict"], json!("Pass"));
    assert_eq!(pass["failed"], json!([]));
    assert_eq!(pass["gaps"], json!([]));
    for gap_status in ["Unavailable", "Simulated", "Stub"] {
        let inc = handle_op(
            "guard_verdict",
            &json!({"checks": [{"status": "Passed"}, {"status": gap_status}]}),
        )
        .unwrap();
        assert_eq!(inc["verdict"], json!("Incomplete"), "{gap_status}");
    }
    // Failed beats gaps.
    let fail = handle_op(
        "guard_verdict",
        &json!({"checks": [{"status": "Stub"}, {"status": "Failed"}]}),
    )
    .unwrap();
    assert_eq!(fail["verdict"], json!("Fail"));
}

#[test]
fn harness_verdict_exact() {
    let rel = handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Passed", "gating": true}]}),
    )
    .unwrap();
    assert_eq!(rel["verdict"], json!("Released"));
    let blocked = handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Failed", "gating": true},
                           {"status": "Stub", "gating": false}]}),
    )
    .unwrap();
    assert_eq!(blocked["verdict"], json!("Blocked"));
    // Non-gating failure does not block; absent gating defaults false.
    let soft = handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Failed"}]}),
    )
    .unwrap();
    assert_eq!(soft["verdict"], json!("Released"));
    for gap_status in ["Stub", "Simulated", "Fabricated"] {
        let inc = handle_op(
            "harness_verdict",
            &json!({"suites": [{"status": gap_status, "gating": false}]}),
        )
        .unwrap();
        assert_eq!(inc["verdict"], json!("Incomplete"), "{gap_status}");
    }
    // Unavailable is a guard gap but not a harness gap (preserved).
    let unavail = handle_op(
        "harness_verdict",
        &json!({"suites": [{"status": "Unavailable", "gating": true}]}),
    )
    .unwrap();
    assert_eq!(unavail["verdict"], json!("Released"));
}

#[test]
fn verdict_payloads_echo() {
    let guard = handle_op(
        "guard_verdict",
        &json!({"checks": [{"id": "a", "status": "Failed"},
                           {"id": "b", "status": "Stub"},
                           {"id": "c", "status": "Passed"}]}),
    )
    .unwrap();
    assert_eq!(guard["failed"], json!([{"id": "a", "status": "Failed"}]));
    assert_eq!(guard["gaps"], json!([{"id": "b", "status": "Stub"}]));
    let harness = handle_op(
        "harness_verdict",
        &json!({"suites": [{"id": "a", "status": "Failed", "gating": true},
                           {"id": "b", "status": "Fabricated", "gating": false}]}),
    )
    .unwrap();
    assert_eq!(
        harness["gating_failures"],
        json!([{"id": "a", "status": "Failed", "gating": true}])
    );
    assert_eq!(
        harness["gaps"],
        json!([{"id": "b", "status": "Fabricated", "gating": false}])
    );
}

#[test]
fn malformed_accounting_rejected() {
    for bad in [
        json!({}),
        json!({"items_in": 10, "outcomes": 7}),
        json!({"items_in": "10", "outcomes": 7, "unchanged_skipped": 3}),
        json!({"items_in": -1, "outcomes": 0, "unchanged_skipped": 0}),
        json!({"items_in": 10, "outcomes": 1.5, "unchanged_skipped": 3}),
    ] {
        assert!(handle_op("accounting", &bad).is_err(), "{bad}");
    }
    // outcomes+unchanged overflow: identity cannot hold, must not panic.
    let over = handle_op(
        "accounting",
        &json!({"items_in": 18446744073709551615u64,
                "outcomes": 18446744073709551615u64,
                "unchanged_skipped": 1}),
    )
    .unwrap();
    assert_eq!(over["holds"], json!(false));
}

#[test]
fn malformed_verdicts_rejected() {
    // Missing/mistyped/empty checks must not vacuously Pass.
    for bad in [
        json!({}),
        json!({"checks": "x"}),
        json!({"checks": []}),
        json!({"checks": [{"status": "failed"}]}),
        json!({"checks": [{"status": "Bogus"}]}),
        json!({"checks": [7]}),
        json!({"checks": [{}]}),
        json!({"checks": [{"status": 7}]}),
    ] {
        assert!(handle_op("guard_verdict", &bad).is_err(), "{bad}");
    }
    // Missing/mistyped/empty suites must not vacuously Release; a
    // string gating flag must not unblock a gating failure.
    for bad in [
        json!({}),
        json!({"suites": "x"}),
        json!({"suites": []}),
        json!({"suites": [{"status": "Failed", "gating": "true"}]}),
        json!({"suites": [{"status": "Bogus", "gating": true}]}),
        json!({"suites": [7]}),
        json!({"suites": [{}]}),
    ] {
        assert!(handle_op("harness_verdict", &bad).is_err(), "{bad}");
    }
}
