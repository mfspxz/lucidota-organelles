use ref_decision_hygiene::handle_op;
use serde_json::json;

#[test]
fn counts_exact() {
    // evidence+verified=2 evidence, plan=1, pause=1, ask=1, boundary=1,
    // done+verified=2 outcome. Score 3200+1200+1400+1000+1200+1600=9600.
    let out = handle_op(
        "counts",
        &json!({"text": "evidence verified plan pause ask boundary done"}),
    )
    .unwrap();
    assert_eq!(out["counts"]["evidence_count"], json!(2));
    assert_eq!(out["counts"]["planning_count"], json!(1));
    assert_eq!(out["counts"]["delay_count"], json!(1));
    assert_eq!(out["counts"]["support_count"], json!(1));
    assert_eq!(out["counts"]["boundary_count"], json!(1));
    assert_eq!(out["counts"]["outcome_count"], json!(2));
    assert_eq!(out["counts"]["impulsive_count"], json!(0));
    assert_eq!(out["counts"]["risk_count"], json!(0));
    assert_eq!(out["score"], json!(9600));
    assert_eq!(out["label"], json!("high_decision_hygiene"));
}

#[test]
fn score_exact_labels() {
    let out = handle_op("score", &json!({"counts": {}})).unwrap();
    assert_eq!(out["score"], json!(0));
    assert_eq!(out["label"], json!("neutral_or_unclear"));
    let out = handle_op("score", &json!({"counts": {"risk_count": 1}})).unwrap();
    assert_eq!(out["score"], json!(-1200));
    assert_eq!(out["label"], json!("critical_risk_or_pain_signal"));
    let out = handle_op("score", &json!({"counts": {"impulsive_count": 2}})).unwrap();
    assert_eq!(out["score"], json!(-3000));
    assert_eq!(out["label"], json!("strained_decision_context"));
    let out = handle_op("score", &json!({"counts": {"evidence_count": 2}})).unwrap();
    assert_eq!(out["score"], json!(3200));
    assert_eq!(out["label"], json!("improving_decision_hygiene"));
    // Clamp at 10000.
    let out = handle_op("score", &json!({"counts": {"evidence_count": 100}})).unwrap();
    assert_eq!(out["score"], json!(10000));
}

#[test]
fn score_mistyped_rejected() {
    // Non-object counts must not launder to a neutral 0.
    assert!(handle_op("score", &json!({"counts": "x"})).is_err());
    assert!(handle_op("score", &json!({})).is_err());
    assert!(handle_op("score", &json!({"counts": {"evidence_count": "5"}})).is_err());
    assert!(handle_op("score", &json!({"counts": {"evidence_count": 1.5}})).is_err());
    assert!(handle_op("score", &json!({"counts": {"evidence_count": -1}})).is_err());
    assert!(handle_op("score", &json!({"counts": {"bogus_count": 1}})).is_err());
    // Overflow class: huge count must reject, not panic/wrap.
    assert!(handle_op(
        "score",
        &json!({"counts": {"evidence_count": 9223372036854775807i64}})
    )
    .is_err());
}

#[test]
fn excerpt_exact_and_n_strict() {
    let out = handle_op("excerpt", &json!({"text": "  a  b\n c "})).unwrap();
    assert_eq!(out["excerpt"], json!("a b c"));
    let out = handle_op("excerpt", &json!({"text": "hello world", "n": 5})).unwrap();
    assert_eq!(out["excerpt"], json!("hello"));
    let out = handle_op("excerpt", &json!({"text": "hello", "n": 0})).unwrap();
    assert_eq!(out["excerpt"], json!(""));
    // Negative n must not wrap to a huge usize (whole text).
    assert!(handle_op("excerpt", &json!({"text": "hello", "n": -1})).is_err());
    assert!(handle_op("excerpt", &json!({"text": "hello", "n": "5"})).is_err());
    assert!(handle_op("excerpt", &json!({"text": "hello", "n": 100001})).is_err());
}

#[test]
fn monthly_exact_and_strict() {
    let out = handle_op(
        "monthly",
        &json!({"rows": [
            {"occurred_at": "2026-01-05", "score": 100},
            {"occurred_at": "2026-01-20", "score": 300},
            {"occurred_at": "2026-02-01", "score": -50},
            {"score": 10}
        ]}),
    )
    .unwrap();
    let months = out["months"].as_array().unwrap();
    assert_eq!(months.len(), 3);
    assert_eq!(months[0]["month"], json!("2026-01"));
    assert_eq!(months[0]["n"], json!(2));
    assert_eq!(months[0]["avg_score"], json!(200.0));
    assert_eq!(months[0]["median_score"], json!(200.0));
    assert_eq!(months[1]["month"], json!("2026-02"));
    assert_eq!(months[1]["avg_score"], json!(-50.0));
    assert_eq!(months[2]["month"], json!("unknown"));
    // Median of 3, avg rounding.
    let out = handle_op(
        "monthly",
        &json!({"rows": [
            {"occurred_at": "2026-03-01", "score": 1},
            {"occurred_at": "2026-03-02", "score": 2},
            {"occurred_at": "2026-03-03", "score": 100}
        ]}),
    )
    .unwrap();
    assert_eq!(out["months"][0]["median_score"], json!(2.0));
    assert_eq!(out["months"][0]["avg_score"], json!(34.33));
    // Mistyped/garbage timestamps must not bucket silently.
    assert!(handle_op(
        "monthly",
        &json!({"rows": [{"occurred_at": 42, "score": 1}]})
    )
    .is_err());
    assert!(handle_op(
        "monthly",
        &json!({"rows": [{"occurred_at": "hello world", "score": 1}]})
    )
    .is_err());
    assert!(handle_op(
        "monthly",
        &json!({"rows": [{"occurred_at": "2026-13-01", "score": 1}]})
    )
    .is_err());
    assert!(handle_op(
        "monthly",
        &json!({"rows": [{"occurred_at": "2026-01-01", "score": "5"}]})
    )
    .is_err());
    // Overflow class: out-of-domain score rejected, no sum/median panic.
    assert!(handle_op(
        "monthly",
        &json!({"rows": [
            {"occurred_at": "2026-01-01", "score": 9223372036854775807i64},
            {"occurred_at": "2026-01-02", "score": 9223372036854775807i64}
        ]})
    )
    .is_err());
}

#[test]
fn compare_halves_exact_and_strict() {
    let out = handle_op(
        "compare_halves",
        &json!({"rows": [
            {"occurred_at": "2026-01-01", "score": 0},
            {"occurred_at": "2026-02-01", "score": 100},
            {"occurred_at": "2026-03-01", "score": 300},
            {"occurred_at": "2026-04-01", "score": 500}
        ]}),
    )
    .unwrap();
    assert_eq!(out["available"], json!(true));
    assert_eq!(out["early_n"], json!(2));
    assert_eq!(out["late_n"], json!(2));
    assert_eq!(out["early_avg_score"], json!(50.0));
    assert_eq!(out["late_avg_score"], json!(400.0));
    assert_eq!(out["delta"], json!(350.0));
    assert_eq!(out["interpretation"], json!("roughly_flat"));
    // Fewer than two dated rows: labelled unavailable (preserved).
    let out = handle_op(
        "compare_halves",
        &json!({"rows": [{"occurred_at": "2026-01-01", "score": 5}, {"score": 9}]}),
    )
    .unwrap();
    assert_eq!(out["available"], json!(false));
    // Mistyped score must not silently become 0 (monthly already rejects).
    assert!(handle_op(
        "compare_halves",
        &json!({"rows": [
            {"occurred_at": "2026-01-01", "score": "5"},
            {"occurred_at": "2026-02-01", "score": 5}
        ]})
    )
    .is_err());
    // Non-string occurred_at must not sort as a dated row.
    assert!(handle_op(
        "compare_halves",
        &json!({"rows": [
            {"occurred_at": 42, "score": 5},
            {"occurred_at": "2026-02-01", "score": 5}
        ]})
    )
    .is_err());
    assert!(handle_op(
        "compare_halves",
        &json!({"rows": [
            {"occurred_at": "not-a-date", "score": 5},
            {"occurred_at": "2026-02-01", "score": 5}
        ]})
    )
    .is_err());
}
