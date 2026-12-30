use ref_jepa::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved79() {
    // Absent b_enc/b_pred and absent lambda defaults.
    let v = handle_op("encoder", &json!({"x":[1,1],"W_enc":[[3,0],[0,4]]})).unwrap();
    assert!((v["s"][0].as_f64().unwrap() - 0.6).abs() < 1e-12);
    let z = json!([[1, 0], [0, 1], [-1, 0], [0, -1]]);
    assert!(handle_op("vicreg", &json!({"Z1":z,"Z2":z})).is_ok());
    // Genuine overflow still rejected (pre-activation sum beyond f64).
    assert!(handle_op("encoder", &json!({"x":[1,1],"W_enc":[[1e308,1e308],[0,1]]})).is_err());
}
#[test]
fn manifest_schemas_closed79() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "encoder" => &["x", "W_enc", "b_enc"],
            "predictor" => &["s_y", "z", "W_pred", "b_pred"],
            "energy" => &["x", "y", "z", "W_enc", "b_enc", "W_pred", "b_pred"],
            "loss_batch" => &["X", "Y", "Z", "W_enc", "b_enc", "W_pred", "b_pred"],
            "collapse_check" => &["X_samples", "W_enc", "b_enc"],
            "vicreg" => &["Z1", "Z2", "lambda_var", "lambda_cov"],
            "init" => &[],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo79() {
    let big = 9007199254740993u64;
    assert!(handle_op("encoder", &json!({"x":[big],"W_enc":[[1]]})).is_err());
    assert!(handle_op("encoder", &json!({"x":[1],"W_enc":[[big]]})).is_err());
    assert!(handle_op(
        "vicreg",
        &json!({"Z1":[[1,0],[0,1]],"Z2":[[1,0],[0,1]],"lambda_var":big})
    )
    .is_err());
    let mut i = json!({"x":[1],"W_enc":[[1]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("encoder", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn validation_order79() {
    // Mistyped lambda masked by malformed Z shape (required first).
    let e = handle_op(
        "vicreg",
        &json!({"Z1":[[1]],"Z2":[[1,2],[3,4]],"lambda_var":"bad"}),
    )
    .unwrap_err();
    assert!(e.message.contains("lambda"), "{}", e.message);
    // Mistyped b_enc masked by malformed x.
    let e = handle_op("encoder", &json!({"x":"bad","W_enc":[[1]],"b_enc":"bad"})).unwrap_err();
    assert!(e.message.contains("b_enc"), "{}", e.message);
    // Matrix element cap masked by a mistyped element (conversion first).
    let mut rows = vec![vec![json!(0); 400]; 400];
    rows[0][0] = json!("bad");
    let e = handle_op("vicreg", &json!({"Z1":rows,"Z2":[[1,0],[0,1]]})).unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
}
#[test]
fn overflow_fallback79() {
    // Variance overflowed although the hinge term max(0, 1-std) is 0
    // for huge std; covariance of a single dim contributes nothing.
    let v = handle_op(
        "vicreg",
        &json!({"Z1":[[1e308],[-1e308]],"Z2":[[1e308],[-1e308]]}),
    )
    .unwrap();
    assert_eq!(v["var_loss"], json!(0.0));
    assert_eq!(v["loss"], json!(0.0));
}
#[test]
fn guard_property79() {
    // Encoder output is unit norm (nonzero input); energy is non-negative.
    let v = handle_op("encoder", &json!({"x":[2,3],"W_enc":[[1,0],[0,1]]})).unwrap();
    let n: f64 = v["s"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap().powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((n - 1.0).abs() < 1e-12);
    let v = handle_op(
        "energy",
        &json!({"x":[2,0],"y":[1,0],"z":[0],"W_enc":[[1,0],[0,1]],"W_pred":[[1,0,0],[0,1,0]]}),
    )
    .unwrap();
    assert!(v["energy"].as_f64().unwrap() >= 0.0);
}
