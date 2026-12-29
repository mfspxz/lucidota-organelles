use ref_rbf_surrogate::handle_op;
use serde_json::json;
#[test]
fn gaussian_and_euclidean_exact() {
    let o = handle_op("gaussian", &json!({"r":1,"epsilon":1})).unwrap();
    assert!((o["value"].as_f64().unwrap() - (-1.0f64).exp()).abs() < 1e-12);
    let o = handle_op("gaussian", &json!({"r":0,"epsilon":2})).unwrap();
    assert_eq!(o["value"], json!(1.0));
    let o = handle_op("euclidean", &json!({"a":[0,0],"b":[3,4]})).unwrap();
    assert_eq!(o["distance"], json!(5.0));
}
#[test]
fn solve_linear_exact_and_pivot() {
    let o = handle_op("solve_linear", &json!({"a":[[2,0],[0,4]],"b":[2,8]})).unwrap();
    assert_eq!(o["x"], json!([1.0, 2.0]));
    let o = handle_op("solve_linear", &json!({"a":[[0,1],[1,0]],"b":[2,3]})).unwrap();
    assert_eq!(o["x"], json!([3.0, 2.0]));
    assert!(handle_op("solve_linear", &json!({"a":[[1,1],[1,1]],"b":[1,2]})).is_err());
}
#[test]
fn fit_predict_exact() {
    let o = handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[2],"ridge":0,"queries":[[0],[1]]}),
    )
    .unwrap();
    assert_eq!(o["weights"], json!([2.0]));
    assert_eq!(o["predictions"][0], json!(2.0));
    assert!((o["predictions"][1].as_f64().unwrap() - 2.0 / (-1.0f64).exp().recip()).abs() < 1e-12);
}
#[test]
fn grid_search_exact_tie_first() {
    let base = json!({"points":[[0]],"values":[2],"ridge":0,"candidates":[[0],[2],[-2]]});
    let o = handle_op("grid_search", &base).unwrap();
    assert_eq!(o["point"], json!([2.0]));
    let mut b2 = base.clone();
    b2["minimize"] = json!(false);
    let o = handle_op("grid_search", &b2).unwrap();
    assert_eq!(o["point"], json!([0.0]));
    assert_eq!(o["value"], json!(2.0));
}
#[test]
fn kernel_and_solve_malformed_rejected() {
    assert!(handle_op("gaussian", &json!({"r":-1})).is_err());
    assert!(handle_op("gaussian", &json!({"r":1,"epsilon":0})).is_err());
    assert!(handle_op("gaussian", &json!({"r":1,"epsilon":-1})).is_err());
    assert!(handle_op("euclidean", &json!({"a":[],"b":[]})).is_err());
    assert!(handle_op("euclidean", &json!({"a":[1],"b":[1,2]})).is_err());
    assert!(handle_op("solve_linear", &json!({"a":[],"b":[]})).is_err());
    assert!(handle_op("solve_linear", &json!({"a":[[1,0]],"b":[1,2]})).is_err());
    assert!(handle_op("solve_linear", &json!({"a":[[1],[0,1]],"b":[1,2]})).is_err());
    assert!(handle_op("solve_linear", &json!({"a":[[1,0],[0,1]],"b":[1]})).is_err());
}
#[test]
fn fit_and_grid_malformed_rejected() {
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0],[1,2]],"values":[1,2],"queries":[[0]]})
    )
    .is_err());
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[]],"values":[1],"queries":[[]]})
    )
    .is_err());
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[1],"epsilon":0,"queries":[[0]]})
    )
    .is_err());
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[1],"ridge":-1,"queries":[[0]]})
    )
    .is_err());
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[1],"queries":[]})
    )
    .is_err());
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0]],"values":[1],"queries":[[0,1]]})
    )
    .is_err());
    assert!(handle_op(
        "grid_search",
        &json!({"points":[[0]],"values":[1],"candidates":[[0]],"minimize":"yes"})
    )
    .is_err());
    assert!(handle_op(
        "grid_search",
        &json!({"points":[[0]],"values":[1],"candidates":[]})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
