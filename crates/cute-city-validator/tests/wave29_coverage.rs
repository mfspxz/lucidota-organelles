use cute_city_validator::organelle::handle_op;
use cute_city_validator::{canonical_json, py_str, py_truthy, receipt_digest, validate};
use serde_json::json;
#[test]
fn non_object_dataset_is_not_valid() {
    for ds in [json!([]), json!("x"), json!(null), json!(42)] {
        let e = validate(&ds);
        assert!(
            e.iter().any(|s| s.contains("DATASET_MALFORMED")),
            "{ds}: {e:?}"
        );
        let o = handle_op("validate", &json!({"dataset": ds})).unwrap();
        assert_eq!(o["valid"], json!(false));
    }
}
#[test]
fn mistyped_tables_not_silently_dropped() {
    let e = validate(&json!({"memberships": "x", "receipt_keys": [], "evidence": {}}));
    for k in ["memberships", "receipt_keys", "evidence"] {
        assert!(
            e.iter()
                .any(|s| s.contains("DATASET_MALFORMED") && s.contains(k)),
            "{k}: {e:?}"
        );
    }
}
#[test]
fn non_object_records_flagged() {
    let e = validate(&json!({"memberships": [42, "x"], "organizations": [null]}));
    assert!(
        e.iter().filter(|s| s.contains("DATASET_MALFORMED")).count() >= 3,
        "{e:?}"
    );
}
#[test]
fn issued_at_must_be_real_date() {
    let mk = |at: &str| json!({"receipts": [{"id":"r1","kind":"k","issued_by":"p","issued_at":at,"detail":"d","signature":"a".repeat(128)}]});
    for bad in [
        "2026-99-99T99:99:99.000000Z",
        "2026-02-29T00:00:00.000000Z",
        "2026-01-01T24:00:00.000000Z",
        "2026-00-10T00:00:00.000000Z",
    ] {
        let e = validate(&mk(bad));
        assert!(
            e.iter()
                .any(|s| s.contains("RECEIPT_ISSUED_AT_NONCANONICAL")),
            "{bad}: {e:?}"
        );
    }
    // 2024 is a leap year: passes date gate, fails later at key resolution.
    let e = validate(&mk("2024-02-29T23:59:59.000000Z"));
    assert!(!e.iter().any(|s| s.contains("NONCANONICAL")), "{e:?}");
    assert!(
        e.iter().any(|s| s.contains("RECEIPT_KEY_UNRESOLVED")),
        "{e:?}"
    );
}
#[test]
fn canonical_and_py_exact_values() {
    assert_eq!(
        canonical_json(&json!({"b":1,"a":[true,null,"é"]})),
        "{\"a\":[true,null,\"é\"],\"b\":1}"
    );
    assert_eq!(canonical_json(&json!(-0.0)), "0");
    assert_eq!(canonical_json(&json!(1e21)), "1e+21");
    assert_eq!(canonical_json(&json!(0.000001)), "0.000001");
    assert_eq!(canonical_json(&json!(0.0000001)), "1e-7");
    assert!(!py_truthy(&json!(0.0)) && py_truthy(&json!(-1)) && !py_truthy(&json!({})));
    assert_eq!(py_str(&json!(null)), "None");
    assert_eq!(py_str(&json!(true)), "True");
    assert_eq!(
        receipt_digest(&json!({"id":"r1"})),
        "0044ff8cdf91077025dba26d591797b2d011c63fad334d8584a311461cbd7af4"
    );
}
#[test]
fn organelle_rejects_non_object_receipt_and_oversize() {
    assert!(handle_op("receipt_digest", &json!({"receipt": []})).is_err());
    assert!(handle_op("receipt_digest", &json!({"receipt": "r1"})).is_err());
    let big = "x".repeat(2_000_000);
    assert!(handle_op("canonical_json", &json!({"value": big})).is_err());
    assert!(handle_op(
        "validate",
        &json!({"dataset": {"memberships": vec![json!({"id":"m"}); 200_000]}})
    )
    .is_err());
}
