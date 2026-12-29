use ref_rectified_flow::handle_op;
use serde_json::json;
#[test]
fn interpolant_exact() {
    let o = handle_op(
        "interpolant",
        &json!({"x0":[[0,2],[10,20]],"x1":[[2,4],[20,40]],"t":[0.25,0.5]}),
    )
    .unwrap();
    assert_eq!(o["x_t"], json!([[0.5, 2.5], [15.0, 30.0]]));
}
#[test]
fn target_and_loss_exact() {
    let o = handle_op("target", &json!({"x0":[[0,1]],"x1":[[2,3]]})).unwrap();
    assert_eq!(o["target"], json!([[2.0, 2.0]]));
    let o = handle_op("loss", &json!({"v_pred":[[3,1]],"x0":[[0,0]],"x1":[[1,1]]})).unwrap();
    assert_eq!(o["loss"], json!(2.0));
}
#[test]
fn euler_and_midpoint_exact() {
    let inp = json!({"x0":[1],"A":[[1]],"c":[0],"d":[0],"steps":2});
    let o = handle_op("euler", &inp).unwrap();
    assert_eq!(o["trajectory"], json!([[1.0], [1.5], [2.25]]));
    let o = handle_op("midpoint", &json!({"x0":[1],"A":[[1]],"steps":1})).unwrap();
    assert_eq!(o["trajectory"], json!([[1.0], [2.5]]));
}
#[test]
fn straightness_exact() {
    let o = handle_op("straightness", &json!({"trajectory":[[0,0],[1,0],[1,1]]})).unwrap();
    assert!((o["straightness"].as_f64().unwrap() - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    let o = handle_op("straightness", &json!({"trajectory":[[0,0],[3,4]]})).unwrap();
    assert_eq!(o["straightness"], json!(1.0));
}
#[test]
fn shape_mismatch_rejected() {
    assert!(handle_op(
        "interpolant",
        &json!({"x0":[[0],[1]],"x1":[[2]],"t":[0.5,0.5]})
    )
    .is_err());
    assert!(handle_op("interpolant", &json!({"x0":[[0,0]],"x1":[[2]],"t":[0.5]})).is_err());
    assert!(handle_op("interpolant", &json!({"x0":[[0]],"x1":[[2]],"t":[0.5,0.5]})).is_err());
    assert!(handle_op("target", &json!({"x0":[[0,0]],"x1":[[2]]})).is_err());
    assert!(handle_op("loss", &json!({"v_pred":[],"x0":[],"x1":[]})).is_err());
    assert!(handle_op("loss", &json!({"v_pred":[[1],[1]],"x0":[[0]],"x1":[[1]]})).is_err());
    assert!(handle_op("loss", &json!({"v_pred":[[1,1]],"x0":[[0]],"x1":[[1]]})).is_err());
}
#[test]
fn solver_and_trajectory_malformed_rejected() {
    for steps in [json!(0), json!(-1), json!(2.5), json!("10"), json!(100001)] {
        assert!(handle_op("euler", &json!({"x0":[1],"A":[[1]],"steps":steps})).is_err());
    }
    assert!(handle_op("euler", &json!({"x0":[1,2],"A":[[1]],"steps":1})).is_err());
    assert!(handle_op("euler", &json!({"x0":[1,2],"A":[[1,0],[0]],"steps":1})).is_err());
    assert!(handle_op(
        "euler",
        &json!({"x0":[1,2],"A":[[1,0],[0,1]],"c":[1],"steps":1})
    )
    .is_err());
    assert!(handle_op("euler", &json!({"x0":[],"A":[],"steps":1})).is_err());
    assert!(handle_op("straightness", &json!({"trajectory":[]})).is_err());
    assert!(handle_op("straightness", &json!({"trajectory":[[0,0],[1]]})).is_err());
    assert!(handle_op("sample_t", &json!({})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
