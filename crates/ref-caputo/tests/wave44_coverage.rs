use ref_caputo::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // absent scale defaults 1.0, absent dt defaults 0.1, alpha=1 decay at 0
    let o = handle_op("decay", &json!({"t":[1],"alpha":1})).unwrap();
    assert!((o["decay"][0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let o = handle_op(
        "ssm_step",
        &json!({"h_history":[[1]],"x":[2],"alpha":1,"A":[[1]],"B":[[1]],"C":[[1]]}),
    )
    .unwrap();
    assert_eq!(o["h_new"], json!([3.0]));
    let o = handle_op("gamma", &json!({"z":-0.5})).unwrap();
    assert!(o["gamma"].as_f64().unwrap() < 0.0);
}
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("gamma", &json!({"z":2,"zz":3})).is_err());
    // typo'd optionals silently fell back to defaults
    assert!(handle_op("decay", &json!({"t":[1],"alpha":1,"scalee":5})).is_err());
    assert!(handle_op(
        "ssm_step",
        &json!({"h_history":[],"x":[2],"alpha":1,"A":[[1]],"B":[[1]],"C":[[1]],"dtt":9})
    )
    .is_err());
    // cross-op field silently dropped
    assert!(handle_op(
        "derivative",
        &json!({"f":[0,1],"t":[0,1],"alpha":0.5,"scale":2})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("gamma", &json!([2])).is_err());
    assert!(handle_op("gamma", &json!("x")).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let big: Vec<f64> = vec![1.0; 100_001];
    assert!(handle_op("decay", &json!({"t":big,"alpha":1})).is_err());
    // derivative is O(n^2): work cap, n=5000 is 12.5M kernel evaluations
    let n = 5000;
    let f: Vec<f64> = (0..n).map(|i| i as f64).collect();
    let t: Vec<f64> = (0..n).map(|i| i as f64).collect();
    assert!(handle_op("derivative", &json!({"f":f,"t":t,"alpha":0.5})).is_err());
    let hist: Vec<Vec<f64>> = vec![vec![1.0]; 100_001];
    assert!(handle_op(
        "ssm_step",
        &json!({"h_history":hist,"x":[2],"alpha":1,"A":[[1]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
}
#[test]
fn mistyped_optionals_rejected() {
    assert!(handle_op("decay", &json!({"t":[1],"alpha":1,"scale":null})).is_err());
    assert!(handle_op(
        "ssm_step",
        &json!({"h_history":[],"x":[2],"alpha":1,"A":[[1]],"B":[[1]],"C":[[1]],"dt":null})
    )
    .is_err());
    assert!(handle_op("derivative", &json!({"f":[0,true],"t":[0,1],"alpha":0.5})).is_err());
}
#[test]
fn numeric_edges_no_negative_zero() {
    let o = handle_op("decay", &json!({"t":[1],"alpha":1,"scale":-0.0})).unwrap();
    assert!(o["decay"][0].as_f64().unwrap().is_sign_positive());
    let o = handle_op(
        "ssm_step",
        &json!({"h_history":[],"x":[1],"alpha":1,"A":[[1]],"B":[[-0.0]],"C":[[1]]}),
    )
    .unwrap();
    assert!(o["h_new"][0].as_f64().unwrap().is_sign_positive());
    assert!(o["y_new"][0].as_f64().unwrap().is_sign_positive());
    // gamma overflow still rejected, not null
    assert!(handle_op("gamma", &json!({"z":1000})).is_err());
}
