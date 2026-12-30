//! Wave67: closed schemas, padded ids, exact values, counterfactuals shape first.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_regret::{handle_op, manifest};
use serde_json::json;
fn acts() -> serde_json::Value {
    json!([{"id":"a","expected_value":10,"cost":1},
           {"id":"b","expected_value":5,"risk":1}])
}
#[test]
fn valid_semantics_preserved() {
    let r = handle_op("rank", &json!({"actions":acts()})).unwrap();
    assert_eq!(r["ranking"][0]["id"], "a");
    assert_eq!(r["ranking"][0]["score"], json!(9.0));
    let s = handle_op("strategy", &json!({"actions":acts()})).unwrap();
    let total: f64 = s["weights"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((total - 1.0).abs() < 1e-12);
    assert_eq!(s["n_actions"], 2);
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        for f in ["actions", "counterfactuals"] {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
            assert_eq!(
                c.input_schema["properties"][f]["maxItems"], 100000,
                "{} {f}",
                c.op
            );
        }
        let item = &c.input_schema["properties"]["actions"]["items"];
        assert_eq!(item["additionalProperties"], false);
        for f in ["id", "expected_value", "cost", "risk"] {
            assert!(item["properties"].get(f).is_some(), "action {f}");
        }
        let cf = &c.input_schema["properties"]["counterfactuals"]["items"];
        assert_eq!(cf["additionalProperties"], false);
        for f in ["action_id", "outcome_value", "probability"] {
            assert!(cf["properties"].get(f).is_some(), "cf {f}");
        }
    }
}
#[test]
fn padded_action_id_rejected() {
    assert!(handle_op(
        "rank",
        &json!({"actions":[
        {"id":" a","expected_value":1}]})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"actions":[
        {"id":"a ","expected_value":1},{"id":"a","expected_value":2}]})
    )
    .is_err());
}
#[test]
fn values_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "rank",
        &json!({"actions":[
        {"id":"a","expected_value":big}]})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"actions":[
        {"id":"a","expected_value":1,"cost":big}]})
    )
    .is_err());
}
#[test]
fn mistyped_counterfactuals_not_masked_by_actions() {
    let e = handle_op("strategy", &json!({"actions":"x","counterfactuals":"y"})).unwrap_err();
    assert!(e.message.contains("counterfactuals"), "{}", e.message);
}
#[test]
fn guard_empty_and_counterfactual_validation() {
    let s = handle_op("strategy", &json!({"actions":[]})).unwrap();
    assert_eq!(s, json!({"weights":{},"n_actions":0}));
    assert!(handle_op(
        "strategy",
        &json!({"actions":acts(),"counterfactuals":[
        {"action_id":"a","outcome_value":1,"probability":2}]})
    )
    .is_err());
    assert!(handle_op(
        "strategy",
        &json!({"actions":acts(),"counterfactuals":[
        {"action_id":"zz","outcome_value":1}]})
    )
    .is_err());
}
