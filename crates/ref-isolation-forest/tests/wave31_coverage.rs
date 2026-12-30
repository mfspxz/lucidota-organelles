//! Wave31 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_isolation_forest::{c_factor, handle_op, score};
use serde_json::json;

#[test]
fn exact_c_and_two_point_score() {
    assert!((c_factor(10) - 3.8579365079365084).abs() < 1e-12);
    assert!((c_factor(256) - 10.24868992563456).abs() < 1e-9);
    // psi=2, one split, leaf size 1: mean_path=1, c(2)=1, score=2^-1.
    let o = score(&json!({"points": [[0.0], [1.0]], "trees": 1, "seed": 42})).unwrap();
    for r in o["scores"].as_array().unwrap() {
        assert_eq!(r["score"], 0.5);
        assert_eq!(r["mean_path"], 1.0);
    }
    assert_eq!(o["height_limit"], 1);
}

#[test]
fn mistyped_optionals_rejected_absent_defaults() {
    let pts = json!([[0.0], [1.0], [2.0], [3.0]]);
    for bad in [
        json!({"points": pts, "trees": "x"}),
        json!({"points": pts, "subsample": 1.5}),
        json!({"points": pts, "seed": -1}),
        json!({"points": pts, "seed": "7"}),
        json!({"points": pts, "trees": true}),
    ] {
        assert!(score(&bad).is_err(), "{bad}");
    }
    let o = score(&json!({"points": pts})).unwrap();
    assert_eq!(o["trees"], 100);
    assert_eq!(o["subsample"], 4);
    assert_eq!(o["seed"], 42);
}

#[test]
fn dim_and_work_bounds() {
    let wide = json!([vec![0.0; 1025], vec![1.0; 1025]]);
    assert!(score(&json!({"points": wide})).is_err());
    // trees * n work budget: 10000 * 201 > 2_000_000.
    let pts: Vec<serde_json::Value> = (0..201).map(|i| json!([i as f64])).collect();
    assert!(score(&json!({"points": pts, "trees": 10000})).is_err());
}

#[test]
fn extreme_split_scores_not_all_half() {
    // hi-lo overflowed to inf, split val inf/NaN, every tree a leaf:
    // all scores faked as exactly 0.5. Convex-combination split fixes it.
    let o = score(&json!({
        "points": [[-1e308], [0.0], [1e308]],
        "trees": 50, "seed": 7
    }))
    .unwrap();
    let scores: Vec<f64> = o["scores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["score"].as_f64().unwrap())
        .collect();
    assert!(scores.iter().all(|s| *s > 0.0 && *s <= 1.0));
    assert!(scores.iter().any(|s| (*s - 0.5).abs() > 1e-9), "{scores:?}");
}

#[test]
fn deterministic_outlier_max() {
    let mut pts: Vec<serde_json::Value> = (0..20)
        .map(|i| json!([(i % 5) as f64 * 0.01, (i / 5) as f64 * 0.01]))
        .collect();
    pts.push(json!([10.0, 10.0]));
    let v = json!({"points": pts, "trees": 100, "seed": 7});
    let a = score(&v).unwrap();
    assert_eq!(a, score(&v).unwrap());
    assert_eq!(a["max_index"], 20);
}

#[test]
fn c_factor_handle_bounds() {
    assert!(handle_op("c_factor", &json!({"n": 10000001})).is_err());
    assert!(handle_op("c_factor", &json!({"n": "3"})).is_err());
    let o = handle_op("c_factor", &json!({"n": 0})).unwrap();
    assert_eq!(o["c"], 0.0);
    assert!(score(&json!([])).is_err());
}
