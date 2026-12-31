use ref_rlct::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved77() {
    let v = handle_op("free_energy", &json!({"n":100,"L0":0.5,"lambda_rlct":2})).unwrap();
    assert!(v["free_energy"].as_f64().unwrap() > 0.0);
    let v = handle_op(
        "bic",
        &json!({"log_likelihood":-50,"n_params":3,"n_samples":100}),
    )
    .unwrap();
    assert!(v["bic"].as_f64().unwrap() > 100.0);
}
#[test]
fn manifest_schemas_closed77() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("bic", vec!["log_likelihood", "n_params", "n_samples"]),
        ("waic", vec!["log_likelihoods"]),
        ("estimate_rlct", vec!["losses", "n_values"]),
        ("free_energy", vec!["n", "L0", "lambda_rlct", "m"]),
        (
            "grokking_threshold",
            vec!["lambda_memorize", "lambda_generalize", "n_train"],
        ),
        ("activation_patterns", vec!["W_layers", "x_samples"]),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_integer_and_echo77() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "bic",
        &json!({"log_likelihood":0,"n_params":big,"n_samples":10})
    )
    .is_err());
    assert!(handle_op("waic", &json!({"log_likelihoods":[[big]]})).is_err());
    assert!(handle_op("free_energy", &json!({"n":big,"L0":0,"lambda_rlct":1})).is_err());
    assert!(handle_op(
        "estimate_rlct",
        &json!({"losses":[big,big],"n_values":[10,100]})
    )
    .is_err());
    let mut i = json!({"log_likelihoods":[[0]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("waic", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn shape_and_optional_first77() {
    let mut rows: Vec<serde_json::Value> = vec![json!(["x"])];
    rows.extend((0..399).map(|_| json!(vec![0; 300])));
    let e = handle_op("waic", &json!({"log_likelihoods":rows})).unwrap_err();
    assert!(e.message.contains("exceeds 100000"), "{}", e.message);
    // aggregate W_layers cap masked by mistyped element in second layer
    let layer1: Vec<serde_json::Value> = (0..300).map(|_| json!(vec![0; 300])).collect();
    let mut layer2: Vec<serde_json::Value> = vec![json!(["x"])];
    layer2.extend((0..99).map(|_| json!(vec![0; 300])));
    let e = handle_op(
        "activation_patterns",
        &json!({"W_layers":[layer1,layer2],"x_samples":[[0]]}),
    )
    .unwrap_err();
    assert!(e.message.contains("W_layers exceeds"), "{}", e.message);
    let e = handle_op("free_energy", &json!({"m":"x"})).unwrap_err();
    assert!(e.message.contains("m must"), "{}", e.message);
}
#[test]
fn intermediate_overflow_finite77() {
    // np*ln(ns) overflowed although bic = -2*ll + np*ln(ns) is finite.
    // Wave111: n_samples is an integer count; fixture changed from
    // e^2 to 7, preserving the overflow/cancellation intent.
    let v = handle_op(
        "bic",
        &json!({"log_likelihood":8.9e307,"n_params":1e308,"n_samples":7}),
    )
    .unwrap();
    let bic = v["bic"].as_f64().unwrap();
    assert!(bic.is_finite() && bic > 0.0 && bic < 1e308, "{bic}");
    // variance sum of squares overflowed although mean variance is finite
    let row: Vec<f64> = (0..10_000)
        .map(|i| if i % 2 == 0 { 3e153 } else { -3e153 })
        .collect();
    let v = handle_op("waic", &json!({"log_likelihoods":[row]})).unwrap();
    let waic = v["waic"].as_f64().unwrap();
    assert!((waic / 1.8e307 - 1.0).abs() < 1e-9, "{waic}");
}
#[test]
fn guard_property77() {
    let v = handle_op("waic", &json!({"log_likelihoods":[[0,0]]})).unwrap();
    assert_eq!(v["waic"], json!(0.0));
    let v = handle_op(
        "activation_patterns",
        &json!({"W_layers":[[[1,0],[0,1]]],"x_samples":[[1,1],[-1,1]]}),
    )
    .unwrap();
    assert_eq!(v["count"], json!(2));
}
