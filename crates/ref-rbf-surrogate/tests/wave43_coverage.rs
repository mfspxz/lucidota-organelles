use ref_rbf_surrogate::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("gaussian", &json!({"r":0})).unwrap();
    assert_eq!(o["value"], json!(1.0));
    let o = handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[2],"queries":[[0]]}),
    )
    .unwrap();
    assert_eq!(o["epsilon"], json!(1.0));
    assert!((o["predictions"][0].as_f64().unwrap() - 2.0).abs() < 1e-6);
    let o = handle_op(
        "grid_search",
        &json!({"points":[[0]],"values":[2],"ridge":0,"candidates":[[2],[-2]]}),
    )
    .unwrap();
    assert_eq!(o["point"], json!([2.0])); // tie: first wins, minimize default
}
#[test]
fn unknown_fields_and_op_rejected() {
    assert!(handle_op("gaussian", &json!({"r":1,"epsilonn":2})).is_err());
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[1],"queries":[[0]],"minimize":true})
    )
    .is_err());
    assert!(handle_op(
        "grid_search",
        &json!({"points":[[0]],"values":[1],"candidates":[[0]],"minimis":false})
    )
    .is_err());
    assert!(handle_op("euclidean", &json!({"a":[0],"b":[1],"epsilon":1})).is_err());
    assert!(handle_op("gaussian", &json!([])).is_err());
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
#[test]
fn euclidean_large_finite_not_inf() {
    // squaring overflowed to inf (null) although true distance is finite
    let o = handle_op("euclidean", &json!({"a":[1e308,1e308],"b":[0,0]})).unwrap();
    let d = o["distance"].as_f64().unwrap();
    assert!(
        d.is_finite() && (d / 1e308 - 2f64.sqrt()).abs() < 1e-12,
        "{d}"
    );
    // true distance beyond f64 range must reject, not emit null
    assert!(handle_op("euclidean", &json!({"a":[1e308],"b":[-1e308]})).is_err());
}
#[test]
fn solve_overflow_not_null() {
    assert!(handle_op("solve_linear", &json!({"a":[[1e-12]],"b":[1e308]})).is_err());
    let o = handle_op("solve_linear", &json!({"a":[[1]],"b":[-0.0]})).unwrap();
    assert_eq!(o["x"][0].to_string(), "0.0");
}
#[test]
fn unbounded_inputs_capped() {
    let a = vec![0.0; 100_001];
    assert!(handle_op("euclidean", &json!({"a":a,"b":vec![0.0;100_001]})).is_err());
    let queries: Vec<_> = (0..100_001).map(|_| json!([0])).collect();
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[1],"queries":queries})
    )
    .is_err());
}
#[test]
fn fit_work_capped() {
    // Gauss-Jordan is O(n^3): n=250 centers is ~15.6M elimination steps
    let points: Vec<_> = (0..250).map(|i| json!([i as f64])).collect();
    let values: Vec<_> = (0..250).map(|_| json!(1)).collect();
    assert!(handle_op(
        "fit_predict",
        &json!({"points":points,"values":values,"queries":[[0]]})
    )
    .is_err());
}
