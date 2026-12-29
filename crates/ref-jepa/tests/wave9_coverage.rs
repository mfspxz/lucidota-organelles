use ref_jepa::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn encoder_exact() {
    let v = handle_op("encoder", &json!({"x":[1,1],"W_enc":[[3,0],[0,4]]})).unwrap();
    close(v["s"][0].as_f64().unwrap(), 0.6);
    close(v["s"][1].as_f64().unwrap(), 0.8);
    let v = handle_op(
        "encoder",
        &json!({"x":[0,0],"W_enc":[[1,0],[0,1]],"b_enc":[3,4]}),
    )
    .unwrap();
    close(v["s"][0].as_f64().unwrap(), 0.6);
    close(v["s"][1].as_f64().unwrap(), 0.8);
}
#[test]
fn predictor_and_energy_exact() {
    let v = handle_op(
        "predictor",
        &json!({"s_y":[1,0],"z":[0,1],"W_pred":[[1,0,0,0],[0,0,0,1]]}),
    )
    .unwrap();
    close(v["p"][0].as_f64().unwrap(), std::f64::consts::FRAC_1_SQRT_2);
    close(v["p"][1].as_f64().unwrap(), std::f64::consts::FRAC_1_SQRT_2);
    // s_x=[1,0], s_y=[1,0], z=[0], W_pred picks s_y -> p=[1,0], energy 0
    let v = handle_op(
        "energy",
        &json!({"x":[2,0],"y":[1,0],"z":[0],
        "W_enc":[[1,0],[0,1]],"W_pred":[[1,0,0],[0,1,0]]}),
    )
    .unwrap();
    close(v["energy"].as_f64().unwrap(), 0.0);
}
#[test]
fn loss_batch_and_collapse_exact() {
    let base = json!({"W_enc":[[1,0],[0,1]],"W_pred":[[1,0,0],[0,1,0]]});
    let mut inp = base.clone();
    inp["X"] = json!([[1, 0], [0, 1]]);
    inp["Y"] = json!([[1, 0], [1, 0]]);
    inp["Z"] = json!([[0], [0]]);
    // energies: 0 and ||[0,1]-[1,0]||^2=2 -> mean 1
    close(
        handle_op("loss_batch", &inp).unwrap()["loss"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    let v = handle_op(
        "collapse_check",
        &json!({"W_enc":[[1,0],[0,1]],"X_samples":[[1,0],[0,1]]}),
    )
    .unwrap();
    close(v["mean_var"].as_f64().unwrap(), 0.25);
    assert_eq!(v["collapsed"], json!(false));
}
#[test]
fn vicreg_exact() {
    let z = json!([[1, 0], [0, 1], [-1, 0], [0, -1]]);
    let v = handle_op("vicreg", &json!({"Z1":z,"Z2":z})).unwrap();
    close(v["var_loss"].as_f64().unwrap(), 0.5856450233410284);
    close(v["cov_loss"].as_f64().unwrap(), 0.0);
    close(v["loss"].as_f64().unwrap(), 25.0 * 0.5856450233410284);
}
#[test]
fn defect_shape_mismatch_rejected_not_panic() {
    assert!(handle_op(
        "encoder",
        &json!({"x":[1,1],"W_enc":[[1,0],[0,1]],"b_enc":[1]})
    )
    .is_err());
    assert!(handle_op("encoder", &json!({"x":[1,1,1],"W_enc":[[1,0],[0,1]]})).is_err());
    assert!(handle_op("encoder", &json!({"x":[1,1],"W_enc":[[1,0],[0]]})).is_err());
    assert!(handle_op("predictor", &json!({"s_y":[1],"z":[0],"W_pred":[[1,0,0]]})).is_err());
}
#[test]
fn defect_empty_and_batch_rejected() {
    let base = json!({"W_enc":[[1,0],[0,1]],"W_pred":[[1,0,0],[0,1,0]]});
    let mut inp = base.clone();
    inp["X"] = json!([]);
    inp["Y"] = json!([]);
    inp["Z"] = json!([]);
    assert!(handle_op("loss_batch", &inp).is_err());
    let mut inp = base.clone();
    inp["X"] = json!([[1, 0], [0, 1]]);
    inp["Y"] = json!([[1, 0]]);
    inp["Z"] = json!([[0], [0]]);
    assert!(handle_op("loss_batch", &inp).is_err());
    assert!(handle_op("collapse_check", &json!({"W_enc":[[1,0]],"X_samples":[]})).is_err());
    assert!(handle_op("vicreg", &json!({"Z1":[[1,0]],"Z2":[[1,0]]})).is_err());
    assert!(handle_op("vicreg", &json!({"Z1":[[1,0],[0,1]],"Z2":[[1],[0]]})).is_err());
}
