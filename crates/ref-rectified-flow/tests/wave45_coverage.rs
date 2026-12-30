use ref_rectified_flow::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // absent steps defaults 10 -> 11 trajectory points; absent c/d = zero
    let o = handle_op("euler", &json!({"x0":[1.0],"A":[[0.0]]})).unwrap();
    assert_eq!(o["trajectory"].as_array().unwrap().len(), 11);
    let o = handle_op(
        "interpolant",
        &json!({"x0":[[0.0]],"x1":[[2.0]],"t":[0.25]}),
    )
    .unwrap();
    assert_eq!(o["x_t"], json!([[0.5]]));
    let o = handle_op("straightness", &json!({"trajectory":[[0.0],[1.0],[2.0]]})).unwrap();
    assert!((o["straightness"].as_f64().unwrap() - 1.0).abs() < 1e-12);
}
#[test]
fn unknown_fields_rejected() {
    // typo'd steps silently fell back to 10
    assert!(handle_op("euler", &json!({"x0":[1.0],"A":[[0.0]],"stepz":5})).is_err());
    assert!(handle_op(
        "interpolant",
        &json!({"x0":[[0.0]],"x1":[[1.0]],"t":[0.5],"zz":1})
    )
    .is_err());
    assert!(handle_op("target", &json!({"x0":[[0.0]],"x1":[[1.0]],"t":[0.5]})).is_err());
    assert!(handle_op("straightness", &json!({"trajectory":[[0.0],[1.0]],"zz":1})).is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    // sample_t is a known op, still rejected (not ported), not not_found
    let e = handle_op("sample_t", &json!({})).unwrap_err();
    assert_eq!(e.code, "rejected");
    assert!(handle_op("target", &json!([])).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let row: Vec<f64> = vec![1.0; 100_001];
    assert!(handle_op("target", &json!({"x0":[row.clone()],"x1":[row]})).is_err());
    // euler work cap: steps * dim^2 (A re-parsed + matvec every step)
    let dim = 100;
    let a: Vec<Vec<f64>> = vec![vec![0.0; dim]; dim];
    let x0: Vec<f64> = vec![1.0; dim];
    assert!(handle_op("euler", &json!({"x0":x0,"A":a,"steps":2000})).is_err());
}
#[test]
fn overflow_outputs_rejected_or_finite() {
    // inf serialized as null before
    assert!(handle_op("target", &json!({"x0":[[-1e308]],"x1":[[1e308]]})).is_err());
    assert!(handle_op(
        "interpolant",
        &json!({"x0":[[0.0]],"x1":[[1e308]],"t":[1e308]})
    )
    .is_err());
    assert!(handle_op(
        "loss",
        &json!({"v_pred":[[1e200]],"x0":[[0.0]],"x1":[[0.0]]})
    )
    .is_err());
    // straightness at 1e308 scale: norm overflowed to inf, inf/inf = NaN -> null
    let o = handle_op(
        "straightness",
        &json!({"trajectory":[[0.0],[1e308],[1.5e308]]}),
    )
    .unwrap();
    assert!((o["straightness"].as_f64().unwrap() - 1.0).abs() < 1e-12);
}
#[test]
fn numeric_edges_no_negative_zero() {
    let o = handle_op("target", &json!({"x0":[[0.0]],"x1":[[-0.0]]})).unwrap();
    assert!(o["target"][0][0].as_f64().unwrap().is_sign_positive());
    let o = handle_op("loss", &json!({"v_pred":[[0.0]],"x0":[[0.0]],"x1":[[0.0]]})).unwrap();
    assert!(o["loss"].as_f64().unwrap().is_sign_positive());
    // mistyped steps rejected, not defaulted
    assert!(handle_op("euler", &json!({"x0":[1.0],"A":[[0.0]],"steps":null})).is_err());
    assert!(handle_op("euler", &json!({"x0":[1.0],"A":[[0.0]],"steps":2.5})).is_err());
}
