use ref_xgboost::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // empty grad_hess, absent reg_lambda/gamma defaults, config defaults
    let o = handle_op("grad_hess", &json!({"y_true":[],"margin":[]})).unwrap();
    assert_eq!(o, json!({"grad":[],"hess":[]}));
    let o = handle_op("config_kwargs", &json!({"num_class":2})).unwrap();
    assert_eq!(o["kwargs"]["tree_method"], json!("hist"));
    // explicit tree_method is honoured, not silently overridden to hist
    let o = handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"tree_method":"approx"}}),
    )
    .unwrap();
    assert_eq!(o["kwargs"]["tree_method"], json!("approx"));
}
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("sigmoid", &json!({"margin":0,"margn":1})).is_err());
    assert!(handle_op(
        "leaf_weight",
        &json!({"gradient_sum":1,"hessian_sum":1,"reg_lambd":5})
    )
    .is_err());
    assert!(handle_op(
        "split_gain",
        &json!({"left_gradient":0,"left_hessian":1,"right_gradient":0,"right_hessian":1,"gama":9})
    )
    .is_err());
    // typo'd config key silently defaulted
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"n_estimator":10}})
    )
    .is_err());
    assert!(handle_op("config_kwargs", &json!({"num_class":2,"confg":{}})).is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("sigmoid", &json!([0])).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let big: Vec<f64> = vec![0.0; 100_001];
    assert!(handle_op("sigmoid", &json!({"margin":big})).is_err());
    let big: Vec<f64> = vec![0.0; 100_001];
    assert!(handle_op("grad_hess", &json!({"y_true":big.clone(),"margin":big})).is_err());
    // absurd config magnitudes silently emitted as kwargs
    assert!(handle_op("config_kwargs", &json!({"num_class":100001})).is_err());
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"n_estimators":1000001}})
    )
    .is_err());
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"learning_rate":1e308}})
    )
    .is_err());
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"max_depth":100000}})
    )
    .is_err());
}
#[test]
fn padded_config_strings_rejected() {
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":3,"config":{"objective":" multi:softprob "}})
    )
    .is_err());
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"eval_metric":" mlogloss"}})
    )
    .is_err());
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"tree_method":" hist "}})
    )
    .is_err());
}
#[test]
fn numeric_edges_scaled_gain_and_no_negative_zero() {
    // true gain is 0 but gl*gl overflowed to inf and the op rejected
    let o = handle_op(
        "split_gain",
        &json!({"left_gradient":1e200,"left_hessian":1e200,
                "right_gradient":1e200,"right_hessian":1e200,"reg_lambda":0}),
    )
    .unwrap();
    assert!(o["gain"].as_f64().unwrap().abs() < 1e185);
    let o = handle_op("leaf_weight", &json!({"gradient_sum":0,"hessian_sum":1})).unwrap();
    assert!(o["weight"].as_f64().unwrap().is_sign_positive());
    let o = handle_op(
        "split_gain",
        &json!({"left_gradient":0,"left_hessian":1,"right_gradient":0,"right_hessian":1}),
    )
    .unwrap();
    assert!(o["gain"].as_f64().unwrap().is_sign_positive());
}
