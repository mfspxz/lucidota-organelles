use ref_xgboost::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved75() {
    let o = handle_op("config_kwargs", &json!({"num_class":2})).unwrap();
    assert_eq!(o["kwargs"]["objective"], json!("binary:logistic"));
    assert_eq!(o["kwargs"]["n_estimators"], json!(96));
    assert!(o["kwargs"].get("num_class").is_none());
    let o = handle_op("leaf_weight", &json!({"gradient_sum":2,"hessian_sum":1})).unwrap();
    assert_eq!(o["weight"], json!(-1.0));
    let o = handle_op(
        "split_gain",
        &json!({"left_gradient":1,"left_hessian":1,"right_gradient":-1,"right_hessian":1}),
    )
    .unwrap();
    assert!((o["gain"].as_f64().unwrap() - 0.5).abs() < 1e-12);
    assert_eq!(
        handle_op("sigmoid", &json!({"margin":0})).unwrap()["p"],
        json!(0.5)
    );
}
#[test]
fn manifest_schemas_closed75() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("sigmoid", vec!["margin"]),
        ("grad_hess", vec!["y_true", "margin"]),
        (
            "leaf_weight",
            vec!["gradient_sum", "hessian_sum", "reg_lambda"],
        ),
        (
            "split_gain",
            vec![
                "left_gradient",
                "left_hessian",
                "right_gradient",
                "right_hessian",
                "reg_lambda",
                "gamma",
            ],
        ),
        ("config_kwargs", vec!["num_class", "config"]),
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
fn identity_and_echo_bounds75() {
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":3,"config":{"objective":"x".repeat(4097)}})
    )
    .is_err());
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"eval_metric":"a\nb"}})
    )
    .is_err());
    assert!(handle_op(
        "config_kwargs",
        &json!({"num_class":2,"config":{"tree_method":"x".repeat(4097)}})
    )
    .is_err());
    let mut inp = json!({"margin":0});
    inp["z".repeat(5000)] = json!(1);
    let e = handle_op("sigmoid", &inp).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(&"z".repeat(5000), &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn exact_and_optional_first75() {
    assert!(handle_op(
        "leaf_weight",
        &json!({"gradient_sum":9007199254740993u64,"hessian_sum":0,"reg_lambda":1})
    )
    .is_err());
    assert!(handle_op("sigmoid", &json!({"margin":[9007199254740993u64]})).is_err());
    let e = handle_op("leaf_weight", &json!({"reg_lambda":"x"})).unwrap_err();
    assert!(e.message.contains("reg_lambda"), "{}", e.message);
    let e = handle_op("split_gain", &json!({"gamma":"x"})).unwrap_err();
    assert!(e.message.contains("gamma"), "{}", e.message);
    let e = handle_op("config_kwargs", &json!({"config":"x"})).unwrap_err();
    assert!(e.message.contains("config"), "{}", e.message);
}
#[test]
fn leaf_overflow75() {
    // h+lam overflows to inf, but -g/(h+lam) = -0.5 is finite
    let o = handle_op(
        "leaf_weight",
        &json!({"gradient_sum":1e308,"hessian_sum":1e308,"reg_lambda":1e308}),
    )
    .unwrap();
    assert!(
        (o["weight"].as_f64().unwrap() + 0.5).abs() < 1e-12,
        "{}",
        o["weight"]
    );
    let o = handle_op(
        "leaf_weight",
        &json!({"gradient_sum":-1e308,"hessian_sum":1e308,"reg_lambda":1e308}),
    )
    .unwrap();
    assert!((o["weight"].as_f64().unwrap() - 0.5).abs() < 1e-12);
}
#[test]
fn guard_property75() {
    for x in [-30.0, -1.0, 0.0, 2.5, 30.0] {
        let p = handle_op("sigmoid", &json!({"margin":x})).unwrap()["p"]
            .as_f64()
            .unwrap();
        let q = handle_op("sigmoid", &json!({"margin":-x})).unwrap()["p"]
            .as_f64()
            .unwrap();
        assert!((p + q - 1.0).abs() < 1e-12);
        assert!((0.0..=1.0).contains(&p));
    }
    let o = handle_op("grad_hess", &json!({"y_true":[0,1],"margin":[0,0]})).unwrap();
    assert_eq!(o["hess"], json!([0.25, 0.25]));
}
