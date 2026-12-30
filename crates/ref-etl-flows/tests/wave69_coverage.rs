//! Wave69: closed schemas, nested identity/payload bounds, gating order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_etl_flows::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let a = handle_op(
        "accounting",
        &json!({"items_in":10,"outcomes":7,"unchanged_skipped":3}),
    )
    .unwrap();
    assert_eq!(a["holds"], json!(true));
    let g = handle_op(
        "guard_verdict",
        &json!({"checks":[{"id":"a","status":"Failed"},{"id":"b","status":"Stub"}]}),
    )
    .unwrap();
    assert_eq!(g["verdict"], json!("Fail"));
    assert_eq!(g["failed"][0]["id"], json!("a"));
    let h = handle_op(
        "harness_verdict",
        &json!({"suites":[{"name":"s","status":"Passed","gating":true}]}),
    )
    .unwrap();
    assert_eq!(h["verdict"], json!("Released"));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    for f in ["items_in", "outcomes", "unchanged_skipped"] {
        assert!(m.contracts[0].input_schema["properties"].get(f).is_some());
    }
    assert_eq!(
        m.contracts[1].input_schema["properties"]["checks"]["maxItems"],
        100000
    );
    assert_eq!(
        m.contracts[2].input_schema["properties"]["suites"]["maxItems"],
        100000
    );
}
#[test]
fn nested_identity_fields_validated() {
    // id/name, when present, are identities echoed in verdicts: they must
    // be non-blank unpadded strings, bounded, and ids unique per list.
    for bad in [
        json!({"checks":[{"id":7,"status":"Passed"}]}),
        json!({"checks":[{"id":" a","status":"Passed"}]}),
        json!({"checks":[{"id":"a","status":"Passed"},{"id":"a","status":"Failed"}]}),
        json!({"checks":[{"name":" b","status":"Passed"}]}),
        json!({"checks":[{"id":"x".repeat(4097),"status":"Passed"}]}),
    ] {
        assert!(handle_op("guard_verdict", &bad).is_err(), "{bad}");
    }
    assert!(handle_op(
        "harness_verdict",
        &json!({"suites":[{"id":"a","status":"Passed"},{"id":"a","status":"Failed","gating":true}]})
    )
    .is_err());
}
#[test]
fn element_payload_bounded() {
    // Passthrough echo must not clone unbounded nested payloads.
    let big = "x".repeat(5000);
    assert!(handle_op(
        "guard_verdict",
        &json!({"checks":[{"status":"Failed","note":big}]})
    )
    .is_err());
    let big = "x".repeat(5000);
    assert!(handle_op(
        "harness_verdict",
        &json!({"suites":[{"status":"Stub","note":big}]})
    )
    .is_err());
}
#[test]
fn gating_not_masked_by_status() {
    let e = handle_op(
        "harness_verdict",
        &json!({"suites":[{"status":"Bogus","gating":"yes"}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("gating"), "{}", e.message);
}
#[test]
fn guard_exact_accounting_and_absent_gating() {
    // u64 accounting is exact beyond 2^53; absent gating defaults false.
    let big = 9007199254740993u64;
    let a = handle_op(
        "accounting",
        &json!({"items_in":big,"outcomes":big-1,"unchanged_skipped":1}),
    )
    .unwrap();
    assert_eq!(a["holds"], json!(true));
    assert_eq!(a["items_in"], json!(big));
    let h = handle_op("harness_verdict", &json!({"suites":[{"status":"Failed"}]})).unwrap();
    assert_eq!(h["verdict"], json!("Released"));
}
