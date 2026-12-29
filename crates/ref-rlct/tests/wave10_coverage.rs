use ref_rlct::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
#[test]
fn bic_exact() {
    let v = handle_op(
        "bic",
        &json!({"log_likelihood":-10,"n_params":2,"n_samples":100}),
    )
    .unwrap();
    close(v["bic"].as_f64().unwrap(), 29.210340371976184);
}
#[test]
fn waic_exact() {
    let v = handle_op("waic", &json!({"log_likelihoods":[[0,0]]})).unwrap();
    close(v["waic"].as_f64().unwrap(), 0.0);
    let v = handle_op("waic", &json!({"log_likelihoods":[[0,-2],[-1,-1]]})).unwrap();
    close(v["waic"].as_f64().unwrap(), 5.132438339033945);
}
#[test]
fn estimate_rlct_exact_slope3() {
    // x=log(log(n)) in {0.5,1,1.5}, log(loss)=2+3x exactly
    let v = handle_op(
        "estimate_rlct",
        &json!({
        "losses":[33.11545195869231,148.4131591025766,665.1416330443618],
        "n_values":[5.2003257647899614,15.154262241479262,88.38383317988601]}),
    )
    .unwrap();
    close(v["lambda_rlct"].as_f64().unwrap(), 3.0);
}
#[test]
fn free_energy_and_grokking_exact() {
    let v = handle_op("free_energy", &json!({"n":100,"L0":0.1,"lambda_rlct":2})).unwrap();
    close(v["free_energy"].as_f64().unwrap(), 19.210340371976184);
    let v = handle_op(
        "free_energy",
        &json!({"n":100,"L0":0.1,"lambda_rlct":2,"m":2}),
    )
    .unwrap();
    close(v["free_energy"].as_f64().unwrap(), 17.683160746168284);
    // (gen-mem)=1: ln(n)-0.05n first negative at n=90
    let v = handle_op(
        "grokking_threshold",
        &json!({
        "lambda_memorize":0.5,"lambda_generalize":1.5,"n_train":1000}),
    )
    .unwrap();
    assert_eq!(v["threshold"], json!(90));
}
#[test]
fn activation_patterns_exact() {
    let v = handle_op(
        "activation_patterns",
        &json!({
        "W_layers":[[[1,-1]]],"x_samples":[[1,0],[0,1],[-1,0],[2,1]]}),
    )
    .unwrap();
    assert_eq!(v["count"], json!(2));
    let v = handle_op(
        "activation_patterns",
        &json!({
        "W_layers":[[[1,0],[0,1]],[[1,1]]],
        "x_samples":[[1,1],[1,-1],[-1,-1]]}),
    )
    .unwrap();
    assert_eq!(v["count"], json!(3));
}
#[test]
fn defect_malformed_rejected_not_nan_or_panic() {
    // bic: negative params / n_samples<=0 gave wrong/NaN->null
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood":-10,"n_params":-1,"n_samples":100})
    )
    .is_err());
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood":-10,"n_params":2,"n_samples":0})
    )
    .is_err());
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood":-10,"n_params":2,"n_samples":-5})
    )
    .is_err());
    // waic: empty matrix / empty row gave 0 / NaN
    assert!(handle_op("waic", &json!({"log_likelihoods":[]})).is_err());
    assert!(handle_op("waic", &json!({"log_likelihoods":[[0],[]]})).is_err());
    assert!(handle_op("waic", &json!({"log_likelihoods":[[0,0],[0]]})).is_err());
    // estimate: non-positive losses silently clamped to 1e-300
    assert!(handle_op(
        "estimate_rlct",
        &json!({"losses":[0,1],"n_values":[10,100]})
    )
    .is_err());
    assert!(handle_op(
        "estimate_rlct",
        &json!({"losses":[-1,1],"n_values":[10,100]})
    )
    .is_err());
    // free_energy: malformed/negative m silently treated as 1; negative lambda
    assert!(handle_op(
        "free_energy",
        &json!({"n":100,"L0":0.1,"lambda_rlct":2,"m":1.5})
    )
    .is_err());
    assert!(handle_op(
        "free_energy",
        &json!({"n":100,"L0":0.1,"lambda_rlct":2,"m":0})
    )
    .is_err());
    assert!(handle_op("free_energy", &json!({"n":100,"L0":0.1,"lambda_rlct":-1})).is_err());
    // grokking: n_train<2 / huge loop / negative memorize lambda
    assert!(handle_op(
        "grokking_threshold",
        &json!({"lambda_memorize":0.5,"lambda_generalize":1.5,"n_train":1})
    )
    .is_err());
    assert!(handle_op(
        "grokking_threshold",
        &json!({"lambda_memorize":0.5,"lambda_generalize":1.5,"n_train":100000000})
    )
    .is_err());
    assert!(handle_op(
        "grokking_threshold",
        &json!({"lambda_memorize":-1,"lambda_generalize":1.5,"n_train":100})
    )
    .is_err());
    // activation: shape mismatch zip-truncated; empty layers
    assert!(handle_op(
        "activation_patterns",
        &json!({"W_layers":[[[1,0,0]]],"x_samples":[[1,1]]})
    )
    .is_err());
    assert!(handle_op(
        "activation_patterns",
        &json!({"W_layers":[],"x_samples":[[1]]})
    )
    .is_err());
    assert!(handle_op(
        "activation_patterns",
        &json!({"W_layers":[[[1],[0,1]]],"x_samples":[[1]]})
    )
    .is_err());
}
