use ref_xgboost::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn sigmoid_exact() {
    approx(
        handle_op("sigmoid", &json!({"margin": 0})).unwrap()["p"]
            .as_f64()
            .unwrap(),
        0.5,
    );
    approx(
        handle_op("sigmoid", &json!({"margin": 2})).unwrap()["p"]
            .as_f64()
            .unwrap(),
        0.8807970779778823,
    );
    let arr = handle_op("sigmoid", &json!({"margin": [-2, 0, 1000, -1000]})).unwrap();
    let p: Vec<f64> = arr["p"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_f64().unwrap())
        .collect();
    approx(p[0], 0.11920292202211755);
    assert_eq!(p[1], 0.5);
    assert_eq!(p[2], 1.0);
    assert_eq!(p[3], 0.0);
}
#[test]
fn grad_hess_exact() {
    let out = handle_op("grad_hess", &json!({"y_true": [1, 0], "margin": [0, 0]})).unwrap();
    assert_eq!(out["grad"], json!([-0.5, 0.5]));
    assert_eq!(out["hess"], json!([0.25, 0.25]));
    let out = handle_op("grad_hess", &json!({"y_true": [1], "margin": [2]})).unwrap();
    approx(out["grad"][0].as_f64().unwrap(), -0.11920292202211755);
    approx(
        out["hess"][0].as_f64().unwrap(),
        0.8807970779778823 * 0.11920292202211755,
    );
    let empty = handle_op("grad_hess", &json!({"y_true": [], "margin": []})).unwrap();
    assert_eq!(empty, json!({"grad": [], "hess": []}));
}
#[test]
fn leaf_and_gain_exact() {
    approx(
        handle_op("leaf_weight", &json!({"gradient_sum": 2, "hessian_sum": 1})).unwrap()["weight"]
            .as_f64()
            .unwrap(),
        -1.0,
    );
    approx(
        handle_op(
            "leaf_weight",
            &json!({"gradient_sum": -3,
        "hessian_sum": 2, "reg_lambda": 0.5}),
        )
        .unwrap()["weight"]
            .as_f64()
            .unwrap(),
        1.2,
    );
    approx(
        handle_op(
            "split_gain",
            &json!({"left_gradient": -2,
        "left_hessian": 1, "right_gradient": 2, "right_hessian": 1}),
        )
        .unwrap()["gain"]
            .as_f64()
            .unwrap(),
        2.0,
    );
    approx(
        handle_op(
            "split_gain",
            &json!({"left_gradient": -1,
        "left_hessian": 0.5, "right_gradient": 3, "right_hessian": 1.5,
        "gamma": 0.1}),
        )
        .unwrap()["gain"]
            .as_f64()
            .unwrap(),
        1.3666666666666667,
    );
}
#[test]
fn config_kwargs_exact() {
    let bin = handle_op("config_kwargs", &json!({"num_class": 2})).unwrap();
    assert_eq!(
        bin["kwargs"],
        json!({"objective": "binary:logistic",
        "n_estimators": 96, "learning_rate": 0.08, "max_depth": 5,
        "subsample": 0.85, "colsample_bytree": 0.85, "reg_lambda": 1.0,
        "min_child_weight": 1.0, "random_state": 414, "n_jobs": -1,
        "eval_metric": "mlogloss", "tree_method": "hist"})
    );
    let multi = handle_op(
        "config_kwargs",
        &json!({"num_class": 3,
        "config": {"n_estimators": 10, "learning_rate": 0.1, "max_depth": 3,
                   "objective": "multi:softprob", "eval_metric": "merror"}}),
    )
    .unwrap();
    assert_eq!(multi["kwargs"]["objective"], json!("multi:softprob"));
    assert_eq!(multi["kwargs"]["num_class"], json!(3));
    assert_eq!(multi["kwargs"]["n_estimators"], json!(10));
    assert_eq!(multi["kwargs"]["eval_metric"], json!("merror"));
}
#[test]
fn numeric_malformed_rejected() {
    for bad in [
        json!({}),
        json!({"margin": "2"}),
        json!({"margin": [0, "x"]}),
        json!({"margin": null}),
    ] {
        assert!(handle_op("sigmoid", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"y_true": [1], "margin": [0, 0]}),
        json!({"y_true": [2], "margin": [0]}),
        json!({"y_true": [-0.5], "margin": [0]}),
        json!({"y_true": ["1"], "margin": [0]}),
    ] {
        assert!(handle_op("grad_hess", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"gradient_sum": 1, "hessian_sum": -1}),
        json!({"gradient_sum": 1, "hessian_sum": 0, "reg_lambda": 0}),
        json!({"gradient_sum": 1, "hessian_sum": 1, "reg_lambda": -2}),
        json!({"gradient_sum": 1e308, "hessian_sum": 1e-308,
                       "reg_lambda": 0}),
    ] {
        assert!(handle_op("leaf_weight", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"left_gradient": 0, "left_hessian": -1,
                       "right_gradient": 0, "right_hessian": 1}),
        json!({"left_gradient": 0, "left_hessian": 0,
                       "right_gradient": 0, "right_hessian": 1, "reg_lambda": 0}),
        json!({"left_gradient": 0, "left_hessian": 1,
                       "right_gradient": 0, "right_hessian": 1, "gamma": -1}),
        json!({"left_gradient": 1e308, "left_hessian": 1,
                       "right_gradient": 0, "right_hessian": 1}),
    ] {
        assert!(handle_op("split_gain", &bad).is_err(), "{bad}");
    }
}
#[test]
fn config_malformed_rejected_not_defaulted() {
    for bad in [
        json!({}),
        json!({"num_class": 0}),
        json!({"num_class": 1}),
        json!({"num_class": -3}),
        json!({"num_class": 2.5}),
        json!({"num_class": 2, "config": "x"}),
        json!({"num_class": 2, "config": {"n_estimators": "10"}}),
        json!({"num_class": 2, "config": {"n_estimators": 0}}),
        json!({"num_class": 2, "config": {"learning_rate": 0}}),
        json!({"num_class": 2, "config": {"learning_rate": "0.1"}}),
        json!({"num_class": 2, "config": {"max_depth": -1}}),
        json!({"num_class": 2, "config": {"subsample": 1.5}}),
        json!({"num_class": 2, "config": {"subsample": 0}}),
        json!({"num_class": 2, "config": {"colsample_bytree": null}}),
        json!({"num_class": 2, "config": {"reg_lambda": -1}}),
        json!({"num_class": 2, "config": {"min_child_weight": -1}}),
        json!({"num_class": 2, "config": {"random_state": -1}}),
        json!({"num_class": 2, "config": {"n_jobs": 0}}),
        json!({"num_class": 2, "config": {"objective": 7}}),
        json!({"num_class": 2, "config": {"objective": "multi:softprob"}}),
        json!({"num_class": 3, "config": {"eval_metric": ""}}),
    ] {
        assert!(handle_op("config_kwargs", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
