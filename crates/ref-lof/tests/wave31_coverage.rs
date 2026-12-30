//! Wave31 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_lof::{compute, handle_op};
use serde_json::json;

fn line() -> serde_json::Value {
    json!({"points": [[0.0], [1.0], [2.0], [10.0]], "k": 1})
}

#[test]
fn exact_1d_scores() {
    // kdist [1,1,1,8], lrd [1,1,1,1/8], lof [1,1,1,8].
    let o = handle_op("score", &line()).unwrap();
    assert_eq!(o["max_index"], 3);
    assert!((o["max_lof"].as_f64().unwrap() - 8.0).abs() < 1e-12);
    for r in o["scores"].as_array().unwrap() {
        if r["index"] != 3 {
            assert!((r["lof"].as_f64().unwrap() - 1.0).abs() < 1e-12, "{r}");
        }
    }
}

#[test]
fn points_and_dim_bounds() {
    let many: Vec<serde_json::Value> = (0..2001).map(|i| json!([i as f64])).collect();
    assert!(handle_op("score", &json!({"points": many, "k": 1})).is_err());
    let wide = vec![0.0; 1025];
    let pts = json!([wide, vec![1.0; 1025], vec![2.0; 1025]]);
    assert!(handle_op("score", &json!({"points": pts, "k": 1})).is_err());
}

#[test]
fn extreme_scale_finite_or_rejected() {
    // Naive squared distance overflows at 1e200 (inf/NaN lof, sort panic).
    let o = handle_op(
        "score",
        &json!({"points": [[0.0], [1e200], [2e200]], "k": 1}),
    )
    .unwrap();
    for r in o["scores"].as_array().unwrap() {
        assert!((r["lof"].as_f64().unwrap() - 1.0).abs() < 1e-9, "{r}");
    }
    // True end-to-end distance exceeds f64::MAX: reject, never null/inf.
    assert!(handle_op(
        "score",
        &json!({"points": [[-1e308], [0.0], [1e308]], "k": 1})
    )
    .is_err());
}

#[test]
fn compute_public_validation() {
    let pts = vec![vec![0.0], vec![1.0], vec![2.0]];
    assert!(compute(&pts, 0).is_err());
    assert!(compute(&pts, 3).is_err());
    assert!(compute(&[], 1).is_err());
    assert!(compute(&[vec![0.0, 1.0], vec![1.0], vec![2.0, 3.0]], 1).is_err());
    assert!(compute(&[vec![0.0], vec![f64::NAN], vec![2.0]], 1).is_err());
    assert!(compute(&[vec![], vec![], vec![]], 1).is_err());
}

#[test]
fn explain_exact_neighbors() {
    let mut v = line();
    v["index"] = json!(3);
    let o = handle_op("explain", &v).unwrap();
    assert!((o["k_distance"].as_f64().unwrap() - 8.0).abs() < 1e-12);
    assert!((o["lrd"].as_f64().unwrap() - 0.125).abs() < 1e-12);
    let nb = o["neighbors"].as_array().unwrap();
    assert_eq!(nb.len(), 1);
    assert_eq!(nb[0]["index"], 2);
    assert!((nb[0]["reachability"].as_f64().unwrap() - 8.0).abs() < 1e-12);
}

#[test]
fn duplicate_and_k_bounds() {
    assert!(handle_op("score", &json!({"points": [[0.0], [1.0], [2.0]], "k": 0})).is_err());
    assert!(handle_op("score", &json!({"points": [[0.0], [1.0], [2.0]], "k": "1"})).is_err());
    assert!(handle_op("score", &json!([])).is_err());
    let mut v = line();
    v["index"] = json!("3");
    assert!(handle_op("explain", &v).is_err());
}
