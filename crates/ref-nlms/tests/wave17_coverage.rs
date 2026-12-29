use ref_nlms::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn predict_exact() {
    let out = handle_op("predict", &json!({"weights": [1, 2], "x": [3, 4]})).unwrap();
    approx(out["prediction"].as_f64().unwrap(), 11.0);
    let zero = handle_op("predict", &json!({"weights": [0, 0], "x": [3, 4]})).unwrap();
    approx(zero["prediction"].as_f64().unwrap(), 0.0);
}

#[test]
fn update_exact() {
    // pred 11, error 4, power 3^2+4^2+5 = 30, mu 0.5:
    // w += 0.5*4*[3,4]/30 = [0.2, 0.2666...].
    let out = handle_op(
        "update",
        &json!({"weights": [1, 2], "x": [3, 4], "target": 15, "mu": 0.5, "eps": 5}),
    )
    .unwrap();
    approx(out["error"].as_f64().unwrap(), 4.0);
    approx(out["weights"][0].as_f64().unwrap(), 1.2);
    approx(out["weights"][1].as_f64().unwrap(), 2.2666666666666666);
}

#[test]
fn train_exact() {
    // Second sample predicts exactly its target after sample one,
    // so its error is 0 and the weights do not move again.
    let out = handle_op(
        "train",
        &json!({"weights": [1, 2], "mu": 0.5, "eps": 5, "samples": [
            [[3, 4], 15],
            [[1, 0], 1.2]
        ]}),
    )
    .unwrap();
    assert_eq!(out["n_samples"], json!(2));
    approx(out["errors"][0].as_f64().unwrap(), 4.0);
    approx(out["errors"][1].as_f64().unwrap(), 0.0);
    approx(out["weights"][0].as_f64().unwrap(), 1.2);
    approx(out["weights"][1].as_f64().unwrap(), 2.2666666666666666);
}

#[test]
fn malformed_shapes_rejected() {
    // Predict must not zip-truncate mismatched dimensions.
    assert!(handle_op("predict", &json!({"weights": [1, 2], "x": [3]})).is_err());
    assert!(handle_op("predict", &json!({"weights": [1], "x": [3, 4]})).is_err());
    assert!(handle_op("predict", &json!({"weights": [], "x": []})).is_err());
    assert!(handle_op("update", &json!({"weights": [], "x": [], "target": 1})).is_err());
}

#[test]
fn malformed_eps_mu_rejected() {
    for eps in [json!(0), json!(-1), json!("1e-9")] {
        assert!(
            handle_op(
                "update",
                &json!({"weights": [0], "x": [0], "target": 1, "eps": eps})
            )
            .is_err(),
            "eps {eps}"
        );
    }
    for mu in [json!(0), json!(2), json!(-0.5), json!("0.5")] {
        assert!(
            handle_op(
                "update",
                &json!({"weights": [1], "x": [1], "target": 1, "mu": mu})
            )
            .is_err(),
            "mu {mu}"
        );
    }
}

#[test]
fn overflow_rejected() {
    assert!(handle_op("predict", &json!({"weights": [1e308], "x": [10]})).is_err());
    assert!(handle_op(
        "update",
        &json!({"weights": [1e308], "x": [1], "target": -1e308, "mu": 1.9, "eps": 1})
    )
    .is_err());
}
