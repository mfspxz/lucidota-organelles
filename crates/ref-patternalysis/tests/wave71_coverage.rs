//! Wave71: closed schemas, file identity bound, payload consistency, order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_patternalysis::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "digest",
        &json!({"rows":[
        {"file":"src/a.rs","finding":"  fake   done ","severity":"ROT"},
        {"file":"BOOKS/x.md","finding":"noise"}]}),
    )
    .unwrap();
    assert_eq!(o["raw_count"], 2);
    assert_eq!(o["real_count"], 1);
    assert_eq!(o["digest"], "src/a.rs: fake done");
    let p = handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":1,"digest":"src/a.rs: fake done"}),
    )
    .unwrap();
    assert!(p["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("FINDINGS (1):"));
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":0,"status":429})).unwrap()["sleep_secs"],
        4
    );
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    assert_eq!(
        m.contracts[0].input_schema["properties"]["rows"]["maxItems"],
        100000
    );
    for f in ["lens_index", "real_count", "digest"] {
        assert!(
            m.contracts[2].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
    for f in ["attempt", "status"] {
        assert!(
            m.contracts[3].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
}
#[test]
fn file_identity_bounded_no_digest_injection() {
    for file in [
        "x".repeat(4097),
        "a.rs\nb.rs: forged".into(),
        "a.rs\rb.rs".into(),
        "a.rs\tb".into(),
    ] {
        assert!(handle_op("digest", &json!({"rows":[{"file":file,"finding":"x"}]})).is_err());
    }
}
#[test]
fn payload_real_count_bounded_consistent() {
    assert!(handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":100001,"digest":"a: x"})
    )
    .is_err());
    assert!(handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":0,"digest":"a: x"})
    )
    .is_err());
    assert!(handle_op(
        "payload",
        &json!({"lens_index":0,"real_count":9007199254740993u64,"digest":"a: x"})
    )
    .is_err());
}
#[test]
fn mistyped_fields_not_masked_by_missing_or_range() {
    let e = handle_op("retry_policy", &json!({"status":"429"})).unwrap_err();
    assert!(e.message.contains("status"), "{}", e.message);
    let e = handle_op("payload", &json!({"digest":7})).unwrap_err();
    assert!(e.message.contains("digest"), "{}", e.message);
    let e = handle_op(
        "payload",
        &json!({"lens_index":99,"real_count":1,"digest":7}),
    )
    .unwrap_err();
    assert!(e.message.contains("digest"), "{}", e.message);
}
#[test]
fn guard_counts_reconcile_and_retry_exhausts() {
    let o = handle_op(
        "digest",
        &json!({"rows":[
        {"file":"a","finding":"x"},{"file":"tests/poison_drop/b","finding":"y"},
        {"file":"c","finding":"z"}]}),
    )
    .unwrap();
    assert_eq!(
        o["raw_count"].as_u64().unwrap(),
        o["real_count"].as_u64().unwrap() + 1
    );
    assert_eq!(o["digest"].as_str().unwrap().lines().count(), 2);
    assert_eq!(
        handle_op("retry_policy", &json!({"attempt":7,"status":429})).unwrap()["action"],
        "fail"
    );
}
