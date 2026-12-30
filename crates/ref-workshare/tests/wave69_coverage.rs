//! Wave69: closed schemas, exact values, group identity, optional order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_workshare::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "allocate",
        &json!({"total_units":1000,"deterministic_target_pct":90,"groups":["a","b"]}),
    )
    .unwrap();
    assert_eq!(o["deterministic_units"], json!(900.0));
    assert_eq!(o["llm_units"], json!(100.0));
    assert_eq!(o["lanes"][0]["llm_units"], json!(50.0));
    let s = handle_op("savings", &json!({"total_units":1000})).unwrap();
    assert_eq!(s["token_savings_pct"], json!(90.0));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
        for f in ["total_units", "deterministic_target_pct", "groups"] {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        assert_eq!(
            c.input_schema["properties"]["groups"]["maxItems"], 100000,
            "{}",
            c.op
        );
    }
}
#[test]
fn values_beyond_exact_range_rejected_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op("allocate", &json!({"total_units":big})).is_err());
    assert!(handle_op(
        "allocate",
        &json!({"total_units":100,"deterministic_target_pct":big})
    )
    .is_err());
    assert!(handle_op("savings", &json!({"total_units":big})).is_err());
}
#[test]
fn group_identity_validated() {
    // Padded names are distinct identities beside the trimmed name, colon
    // names make model_group:<name> edges ambiguous, length unbounded.
    for groups in [
        json!([" a", "a"]),
        json!(["a:b"]),
        json!(["x".repeat(4097)]),
    ] {
        assert!(
            handle_op("allocate", &json!({"total_units":100,"groups":groups})).is_err(),
            "{groups}"
        );
    }
}
#[test]
fn mistyped_optionals_not_masked_by_total() {
    let e = handle_op("allocate", &json!({"deterministic_target_pct":"x"})).unwrap_err();
    assert!(
        e.message.contains("deterministic_target_pct"),
        "{}",
        e.message
    );
    let e = handle_op("allocate", &json!({"groups":"x"})).unwrap_err();
    assert!(e.message.contains("string array"), "{}", e.message);
    let groups: Vec<_> = (0..100_001).map(|i| format!("g{i}")).collect();
    let e = handle_op("allocate", &json!({"groups":groups})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
    let e = handle_op("savings", &json!({"groups":[7]})).unwrap_err();
    assert!(e.message.contains("string array"), "{}", e.message);
}
#[test]
fn guard_defaults_and_huge_total() {
    let o = handle_op("allocate", &json!({"total_units":400})).unwrap();
    assert_eq!(o["deterministic_target_pct"], json!(90.0));
    assert_eq!(o["lanes"].as_array().unwrap().len(), 4);
    assert_eq!(o["lanes"][0]["group"], json!("codex"));
    let o = handle_op(
        "allocate",
        &json!({"total_units":1e308,"deterministic_target_pct":100,"groups":["a"]}),
    )
    .unwrap();
    assert_eq!(o["deterministic_units"].as_f64().unwrap(), 1e308);
    assert_eq!(o["llm_units"], json!(0.0));
}
