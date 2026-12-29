// Wave5 thin-coverage: ref-koopman had 1 manifest test / 496 src LOC.
use ref_koopman::handle_op;
use serde_json::json;
#[test]
fn lift_degree2_polynomial() {
    let r = handle_op("lift", &json!({"x":[2.0,3.0],"degree":2})).unwrap();
    assert_eq!(r["lifted"], json!([2.0, 3.0, 4.0, 9.0, 6.0]));
    assert!(r["warning"].is_null());
}
#[test]
fn lift_degree1_identity() {
    let r = handle_op("lift", &json!({"x":[2.0,-1.0],"degree":1})).unwrap();
    assert_eq!(r["lifted"], json!([2.0, -1.0]));
}
#[test]
fn lift_degree3_warns_fallback() {
    let r = handle_op("lift", &json!({"x":[2.0],"degree":3})).unwrap();
    assert!(r["warning"].as_str().unwrap().contains("not implemented"));
}
#[test]
fn forecast_swap_matrix() {
    let r = handle_op(
        "forecast",
        &json!({"K":[[0.0,1.0],[1.0,0.0]],"x0":[1.0,2.0],"steps":2}),
    )
    .unwrap();
    assert_eq!(r["forecast"], json!([[2.0, 1.0], [1.0, 2.0]]));
}
#[test]
fn reconstruction_identity_zero_mse() {
    let r = handle_op(
        "reconstruction",
        &json!({"K":[[1.0,0.0],[0.0,1.0]],"trajectory":[[1.0,2.0],[1.0,2.0],[1.0,2.0]]}),
    )
    .unwrap();
    assert_eq!(r["mse"], 0.0);
}
#[test]
fn fit_exponential_eigenvalue_two() {
    let r = handle_op(
        "fit",
        &json!({"trajectory":[[1.0],[2.0],[4.0],[8.0]],"rank":1}),
    )
    .unwrap();
    let ev = &r["eigenvalues"][0];
    assert!((ev[0].as_f64().unwrap() - 2.0).abs() < 1e-6, "ev={ev}");
    assert!(ev[1].as_f64().unwrap().abs() < 1e-6);
}
#[test]
fn short_trajectory_and_unknown_op_err() {
    assert!(handle_op("fit", &json!({"trajectory":[[1.0]]})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
