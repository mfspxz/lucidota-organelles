use ref_rlct::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // absent m defaults 1
    let o = handle_op(
        "free_energy",
        &json!({"n":100.0,"L0":0.5,"lambda_rlct":2.0}),
    )
    .unwrap();
    let expect = 100.0 * 0.5 + 2.0 * 100f64.ln();
    assert!((o["free_energy"].as_f64().unwrap() - expect).abs() < 1e-9);
    let o = handle_op(
        "bic",
        &json!({"log_likelihood":-10.0,"n_params":3,"n_samples":100}),
    )
    .unwrap();
    assert!((o["bic"].as_f64().unwrap() - (20.0 + 3.0 * 100f64.ln())).abs() < 1e-9);
    let o = handle_op(
        "activation_patterns",
        &json!({"W_layers":[[[1.0]]],"x_samples":[[1.0],[-1.0]]}),
    )
    .unwrap();
    assert_eq!(o["count"], json!(2));
}
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood":-1.0,"n_params":1,"n_samples":10,"zz":1})
    )
    .is_err());
    // typo'd m silently fell back to 1
    assert!(handle_op(
        "free_energy",
        &json!({"n":100.0,"L0":0.5,"lambda_rlct":2.0,"mm":3})
    )
    .is_err());
    assert!(handle_op("waic", &json!({"log_likelihoods":[[-1.0]],"zz":1})).is_err());
    assert!(handle_op(
        "grokking_threshold",
        &json!({"lambda_memorize":1.0,"lambda_generalize":2.0,"n_train":100,"zz":1})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("bic", &json!([])).is_err());
    assert!(handle_op("waic", &json!("x")).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let row: Vec<f64> = vec![-1.0; 100_001];
    assert!(handle_op("waic", &json!({"log_likelihoods":[row]})).is_err());
    // activation_patterns: quadratic distinct-pattern scan work cap
    let w: Vec<Vec<f64>> = (0..16)
        .map(|i| {
            let mut r = vec![0.0; 16];
            r[i] = 1.0;
            r
        })
        .collect();
    let samples: Vec<Vec<f64>> = (0..3_000)
        .map(|i| {
            (0..16)
                .map(|j| ((i >> (j % 12)) & 1) as f64 * 2.0 - 1.0)
                .collect()
        })
        .collect();
    assert!(handle_op(
        "activation_patterns",
        &json!({"W_layers":[w],"x_samples":samples})
    )
    .is_err());
}
#[test]
fn overflow_outputs_rejected_or_finite() {
    // bic/free_energy inf serialized as null before
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood":-1e308,"n_params":1,"n_samples":10})
    )
    .is_err());
    assert!(handle_op(
        "free_energy",
        &json!({"n":1e308,"L0":1e308,"lambda_rlct":1.0})
    )
    .is_err());
    // waic overflowed to inf/null at 1e308 scale (mean sum -> inf, var -> NaN)
    assert!(handle_op("waic", &json!({"log_likelihoods":[[1e308, 1e308]]}),).is_err());
    assert!(handle_op("waic", &json!({"log_likelihoods":[[1e308, -1e308]]}),).is_err());
    // large-but-representable waic stays finite and exact
    let o = handle_op("waic", &json!({"log_likelihoods":[[8e307, 8e307]]})).unwrap();
    assert!((o["waic"].as_f64().unwrap() / -1.6e308 - 1.0).abs() < 1e-12);
}
#[test]
fn degenerate_inputs_rejected() {
    // empty x_samples silently counted 0 patterns before
    assert!(handle_op(
        "activation_patterns",
        &json!({"W_layers":[[[1.0]]],"x_samples":[]})
    )
    .is_err());
    // fractional sub-1 sample count accepted before
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood":-1.0,"n_params":1,"n_samples":0.5})
    )
    .is_err());
    // empty losses/n_values
    assert!(handle_op("estimate_rlct", &json!({"losses":[],"n_values":[]})).is_err());
    // mistyped m rejected, not defaulted
    assert!(handle_op(
        "free_energy",
        &json!({"n":100.0,"L0":0.5,"lambda_rlct":2.0,"m":null})
    )
    .is_err());
}
