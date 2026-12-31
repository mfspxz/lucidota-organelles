use ref_entropic_damper::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_preserved() {
    let r = handle_op("pruning", &json!({"t":0.0})).unwrap();
    assert!((r["probability"].as_f64().unwrap() - 0.9).abs() < 1e-12);
    let r = handle_op("weights", &json!({"classifications":["a","a","b"]})).unwrap();
    assert!((r["weights"]["a"].as_f64().unwrap() - 2.0 / 3.0).abs() < 1e-12);
}
#[test]
fn guard_features_empty_weights() {
    let r = handle_op("features", &json!({"text":"evidence proof"})).unwrap();
    assert!(r["features"].is_object());
    let r = handle_op("weights", &json!({"classifications":[]})).unwrap();
    assert_eq!(r["weights"], json!({}));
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
fn defect_echo_and_identity_control() {
    let k = "x".repeat(5000);
    assert!(
        handle_op("features", &json!({"text":"hi",k:1}))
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
    assert!(handle_op("weights", &json!({"classifications":["a\u{1}b"]})).is_err());
    assert!(handle_op("weights", &json!({"classifications":["c".repeat(5000)]})).is_err());
}
#[test]
fn defect_total_budgets() {
    let big = "c".repeat(600_000);
    assert!(handle_op("weights", &json!({"classifications":[big.clone(),big]})).is_err());
    let text = "evidence ".repeat(70_000);
    let ev = |id: &str| json!({"id":id,"classification":"a","text":text,"timestamp":0.0});
    assert!(handle_op(
        "sequence",
        &json!({"hypothesis_id":"h","evidences":[ev("e1"),ev("e2")],"seed":1})
    )
    .is_err());
}
#[test]
fn defect_exact_integer_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("hybrid_likelihood", &json!({"raw_likelihood":big,"t":0.0})).is_err());
    assert!(handle_op("pruning", &json!({"t":big})).is_err());
}
