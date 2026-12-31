use ref_krampus_chrono::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_preserved() {
    let r = handle_op("parse", &json!({"raw":"2026-01-01"})).unwrap();
    assert_eq!(r["epoch"], json!(1767225600.0));
    let r = handle_op("parse", &json!({"raw":"Jan 1, 2026"})).unwrap();
    assert_eq!(r["epoch"], json!(1767225600.0));
}
#[test]
fn guard_garbage_null_and_empty_curve() {
    assert!(handle_op("parse", &json!({"raw":"garbage"})).unwrap()["epoch"].is_null());
    assert_eq!(
        handle_op("circadian", &json!({"timestamps":[],"bins":3})).unwrap()["curve"],
        json!([0.0, 0.0, 0.0])
    );
}
#[test]
fn defect_schema_closed() {
    for c in manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
}
#[test]
fn defect_echo_and_path_control() {
    let k = "x".repeat(5000);
    assert!(
        handle_op("parse", &json!({"raw":"2026-01-01",k:1}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    assert!(
        handle_op(&"y".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    assert!(handle_op("candidates", &json!({"path":"a\u{1}b.md"})).is_err());
}
#[test]
fn defect_timestamp_strictness() {
    for raw in ["0000-01-01", "1800-01-01", "9999-01-01"] {
        assert!(
            handle_op("parse", &json!({"raw":raw})).unwrap()["epoch"].is_null(),
            "{raw}"
        );
    }
    let big = 9007199254740993u64;
    assert!(handle_op("circadian", &json!({"timestamps":[big]})).is_err());
}
#[test]
fn defect_optionals_validated_first() {
    let e = handle_op("circadian", &json!({"timestamps":"bad","bins":"x"})).unwrap_err();
    assert!(e.message.contains("bins"), "{}", e.message);
    let e = handle_op(
        "candidates",
        &json!({"path":"x.md","text":"t".repeat(1_000_001),"mtime":"soon"}),
    )
    .unwrap_err();
    assert!(e.message.contains("mtime"), "{}", e.message);
}
