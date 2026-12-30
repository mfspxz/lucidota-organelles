use ref_decision_hygiene::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let v = handle_op("score", &json!({"counts":{"evidence_count":2}})).unwrap();
    assert_eq!(v["score"], 3200);
    let v = handle_op("monthly", &json!({"rows":[{"occurred_at":"2026-01-15T10:00:00Z","score":100},{"occurred_at":null,"score":300}]})).unwrap();
    assert_eq!(v["months"][0]["month"], "2026-01");
    let v = handle_op("excerpt", &json!({"text":"  a  b\n c "})).unwrap();
    assert_eq!(v["excerpt"], "a b c");
    let v = handle_op("compare_halves", &json!({"rows":[{"occurred_at":"2026-01-01","score":0},{"occurred_at":"2026-02-01","score":100}]})).unwrap();
    assert_eq!(v["available"], true);
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(handle_op("score", &json!({"counts":{},"bogus":1})).is_err());
    assert!(
        handle_op("excerpt", &json!({"text":"hi","nn":5})).is_err(),
        "typo n"
    );
    assert!(handle_op("counts", &json!([1])).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn calendar_and_canonical_timestamps() {
    assert!(handle_op("compare_halves", &json!({"rows":[{"occurred_at":"2026-02-31","score":0},{"occurred_at":"2026-03-01","score":1}]})).is_err(), "Feb 31");
    assert!(handle_op("compare_halves", &json!({"rows":[{"occurred_at":"2026-01-01garbage","score":0},{"occurred_at":"2026-03-01","score":1}]})).is_err());
    assert!(handle_op(
        "monthly",
        &json!({"rows":[{"occurred_at":"2026-01XYZ","score":0}]})
    )
    .is_err());
    assert!(
        handle_op(
            "monthly",
            &json!({"rows":[{"occurred_at":"2026-01-99","score":0}]})
        )
        .is_err(),
        "day 99 bucketed"
    );
    assert!(
        handle_op(
            "monthly",
            &json!({"rows":[{"occurred_at":" 2026-01-01","score":0}]})
        )
        .is_err(),
        "padded"
    );
}
#[test]
fn mistyped_rows_not_silently_dropped() {
    // Non-object rows were silently skipped by compare_halves.
    assert!(handle_op("compare_halves", &json!({"rows":["oops",{"occurred_at":"2026-01-01","score":0},{"occurred_at":"2026-02-01","score":1}]})).is_err());
    assert!(handle_op("monthly", &json!({"rows":[7]})).is_err());
    // Undated object rows remain skipped (pre-existing semantics).
    let v = handle_op("compare_halves", &json!({"rows":[{"score":5},{"occurred_at":"2026-01-01","score":0},{"occurred_at":"2026-02-01","score":1}]})).unwrap();
    assert_eq!(v["available"], true);
}
#[test]
fn negative_zero_normalized() {
    let v = handle_op("monthly", &json!({"rows":[{"occurred_at":"2026-01-01","score":0},{"occurred_at":"2026-01-02","score":0}]})).unwrap();
    assert!(v["months"][0]["avg_score"]
        .as_f64()
        .unwrap()
        .is_sign_positive());
    // delta rounding to -0.0: early 1, late 0 over many rows -> avg diff tiny negative.
    let mut rows = vec![];
    for i in 0..200 {
        rows.push(
            json!({"occurred_at":format!("2026-01-{:02}", (i%28)+1),"score": if i==0 {1} else {0}}),
        );
    }
    for i in 0..200 {
        rows.push(json!({"occurred_at":format!("2026-02-{:02}", (i%28)+1),"score":0}));
    }
    let v = handle_op("compare_halves", &json!({"rows":rows})).unwrap();
    assert!(
        v["delta"].as_f64().unwrap().is_sign_positive(),
        "delta -0.0: {}",
        v["delta"]
    );
}
#[test]
fn unbounded_inputs_capped() {
    let rows: Vec<_> = (0..100_001)
        .map(|_| json!({"occurred_at":"2026-01-01","score":0}))
        .collect();
    assert!(handle_op("monthly", &json!({"rows":rows})).is_err());
    let rows: Vec<_> = (0..100_001)
        .map(|_| json!({"occurred_at":"2026-01-01","score":0}))
        .collect();
    assert!(handle_op("compare_halves", &json!({"rows":rows})).is_err());
    let big = "evidence ".repeat(200_000);
    assert!(handle_op("counts", &json!({"text":big})).is_err());
    let big = "a".repeat(1_000_001);
    assert!(handle_op("excerpt", &json!({"text":big})).is_err());
}
