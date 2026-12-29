use ref_voronoi::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn distance_exact() {
    let out = handle_op("distance", &json!({"a": [0, 0], "b": [3, 4]})).unwrap();
    approx(out["distance"].as_f64().unwrap(), 5.0);
    let same = handle_op("distance", &json!({"a": [2, -1], "b": [2, -1]})).unwrap();
    approx(same["distance"].as_f64().unwrap(), 0.0);
    let neg = handle_op("distance", &json!({"a": [-1, -2], "b": [2, 2]})).unwrap();
    approx(neg["distance"].as_f64().unwrap(), 5.0);
}

#[test]
fn nearest_exact_tie_by_index() {
    let out = handle_op(
        "nearest",
        &json!({"point": [1, 1], "seeds": [[0, 0], [2, 2], [5, 5]]}),
    )
    .unwrap();
    assert_eq!(out["seed_index"], json!(0));
    approx(out["distance"].as_f64().unwrap(), std::f64::consts::SQRT_2);
    let far = handle_op(
        "nearest",
        &json!({"point": [4, 4], "seeds": [[0, 0], [2, 2], [5, 5]]}),
    )
    .unwrap();
    assert_eq!(far["seed_index"], json!(2));
    approx(far["distance"].as_f64().unwrap(), std::f64::consts::SQRT_2);
}

#[test]
fn assign_exact() {
    let out = handle_op(
        "assign",
        &json!({"seeds": [[0, 0], [10, 0]],
                "points": [[1, 1], [9, -1], [5, 0], [0, 0]]}),
    )
    .unwrap();
    assert_eq!(
        out["regions"]["0"],
        json!([[1.0, 1.0], [5.0, 0.0], [0.0, 0.0]])
    );
    assert_eq!(out["regions"]["1"], json!([[9.0, -1.0]]));
    assert_eq!(out["counts"], json!([3, 1]));
    assert_eq!(out["n_points"], json!(4));
    assert_eq!(out["n_seeds"], json!(2));
}

#[test]
fn malformed_points_rejected() {
    assert!(handle_op("distance", &json!({"a": [0], "b": [1, 1]})).is_err());
    assert!(handle_op("distance", &json!({"a": [0, "x"], "b": [1, 1]})).is_err());
    assert!(handle_op("distance", &json!({"a": [0, 0, 0], "b": [1, 1]})).is_err());
    assert!(handle_op("nearest", &json!({"point": [0, 0], "seeds": []})).is_err());
    assert!(handle_op("assign", &json!({"seeds": [], "points": [[0, 0]]})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}

#[test]
fn overflow_rejected_not_null() {
    // Difference overflows f64; JSON null distance is a wrong value, not an answer.
    assert!(handle_op("distance", &json!({"a": [-1e308, 0], "b": [1e308, 0]})).is_err());
    assert!(handle_op(
        "nearest",
        &json!({"point": [-1e308, 0], "seeds": [[1e308, 0]]})
    )
    .is_err());
    assert!(handle_op(
        "assign",
        &json!({"seeds": [[1e308, 0]], "points": [[-1e308, 0]]})
    )
    .is_err());
}

#[test]
fn assign_empty_points() {
    let out = handle_op("assign", &json!({"seeds": [[0, 0], [1, 1]], "points": []})).unwrap();
    assert_eq!(out["regions"], json!({"0": [], "1": []}));
    assert_eq!(out["counts"], json!([0, 0]));
    let none = handle_op("assign", &json!({"seeds": [], "points": []})).unwrap();
    assert_eq!(none["regions"], json!({}));
    assert_eq!(none["counts"], json!([]));
    assert_eq!(none["n_points"], json!(0));
    assert_eq!(none["n_seeds"], json!(0));
}
