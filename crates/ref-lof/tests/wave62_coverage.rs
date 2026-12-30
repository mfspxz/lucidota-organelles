//! Wave62 coverage: unknown fields, integral-float k/index, work
//! budget, explain index validated before compute (HOLD Jan1).
use ref_lof::{handle_op, manifest};
use serde_json::json;

fn line() -> serde_json::Value {
    json!({"points": [[0.0], [1.0], [2.0], [10.0]], "k": 1})
}

#[test]
fn valid_semantics_preserved() {
    let o = handle_op("score", &line()).unwrap();
    assert_eq!(o["max_index"], 3);
    assert!((o["max_lof"].as_f64().unwrap() - 8.0).abs() < 1e-12);
    let mut v = line();
    v["index"] = json!(3);
    let o = handle_op("explain", &v).unwrap();
    assert!((o["lrd"].as_f64().unwrap() - 0.125).abs() < 1e-12);
}

#[test]
fn unknown_field_score_rejected() {
    // "index" on score and typo'd extras were silently ignored.
    let mut v = line();
    v["index"] = json!(3);
    assert!(handle_op("score", &v).is_err());
    let mut v = line();
    v["kk"] = json!(2);
    assert!(handle_op("score", &v).is_err());
}

#[test]
fn unknown_field_explain_and_closed_schema() {
    let mut v = line();
    v["index"] = json!(3);
    v["label"] = json!("outlier");
    assert!(handle_op("explain", &v).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
    }
}

#[test]
fn integral_float_k_index_accepted() {
    let o = handle_op(
        "score",
        &json!({"points": [[0.0], [1.0], [2.0], [10.0]], "k": 1.0}),
    )
    .unwrap();
    assert_eq!(o["k"], 1);
    let o = handle_op(
        "explain",
        &json!({"points": [[0.0], [1.0], [2.0], [10.0]], "k": 1, "index": 3.0}),
    )
    .unwrap();
    assert_eq!(o["index"], 3);
    assert!(handle_op("score", &json!({"points": [[0.0], [1.0], [2.0]], "k": 1.5})).is_err());
    assert!(handle_op(
        "explain",
        &json!({"points": [[0.0], [1.0], [2.0]], "k": 1, "index": -1})
    )
    .is_err());
}

#[test]
fn work_budget_cap() {
    // n=2000 x dim=1024 was admitted: O(n^2 * dim) ~ 4e9 operations.
    // 200 x 1024 already exceeds the work budget.
    let pts: Vec<serde_json::Value> = (0..200).map(|i| json!(vec![i as f64; 1024])).collect();
    let e = handle_op("score", &json!({"points": pts, "k": 1})).unwrap_err();
    assert!(e.message.contains("work"), "{}", e.message);
    // Modest wide input still scores.
    let pts: Vec<serde_json::Value> = (0..10).map(|i| json!(vec![i as f64; 1024])).collect();
    assert!(handle_op("score", &json!({"points": pts, "k": 1})).is_ok());
}

#[test]
fn explain_index_validated_before_compute() {
    // Index was checked only after the full O(n^2) compute, so compute
    // errors masked a bad index (and the compute was wasted).
    let e = handle_op(
        "explain",
        &json!({"points": [[-1e308], [0.0], [1e308]], "k": 1, "index": 99}),
    )
    .unwrap_err();
    assert!(e.message.contains("index"), "{}", e.message);
    let e = handle_op(
        "explain",
        &json!({"points": [[0.0], [0.0], [2.0]], "k": 1, "index": "3"}),
    )
    .unwrap_err();
    assert!(e.message.contains("index"), "{}", e.message);
}
