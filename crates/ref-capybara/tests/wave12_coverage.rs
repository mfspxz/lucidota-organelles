use ref_capybara::handle_op;
use serde_json::json;
#[test]
fn social_exact() {
    let o = handle_op(
        "social",
        &json!({"x":[0,10],"g_best":[10,10],"k":1,"r1":0.5}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([5.0, 10.0]));
    assert_eq!(o["r1"], json!(0.5));
    let o = handle_op(
        "social",
        &json!({"x":[0,10],"g_best":[10,10],"k":2,"r1":0.5}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([5.0, 5.0]));
    let o = handle_op("social", &json!({"x":[3],"g_best":[9],"r1":0})).unwrap();
    assert_eq!(o["x"], json!([3.0]));
}
#[test]
fn social_seed_and_evasion_exact() {
    let o = handle_op("social", &json!({"x":[0],"g_best":[1],"seed":0})).unwrap();
    assert!(
        (o["r1"].as_f64().unwrap() - 0.8444218515250481).abs() < 1e-15
    );
    assert!(
        (o["x"][0].as_f64().unwrap() - 0.8444218515250481).abs() < 1e-15
    );
    let o = handle_op("evasion_delta", &json!({"t":0,"t_max":10})).unwrap();
    assert_eq!(o["delta"], json!(1.0));
    let o = handle_op("evasion_delta", &json!({"t":10,"t_max":10})).unwrap();
    assert!((o["delta"].as_f64().unwrap() - (-3.0f64).exp()).abs() < 1e-15);
    let o = handle_op(
        "evasion_delta",
        &json!({"t":5,"t_max":10,"delta_max":2,"alpha":3}),
    )
    .unwrap();
    assert!((o["delta"].as_f64().unwrap() - 0.44626032029685964).abs() < 1e-15);
}
#[test]
fn predator_exact() {
    let o = handle_op(
        "predator",
        &json!({"x":[10,-10],"delta":0.5,"r2":1}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([15.0, -15.0]));
    let o = handle_op(
        "predator",
        &json!({"x":[10,-10],"delta":0.5,"r2":0}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([5.0, -5.0]));
    let o = handle_op(
        "predator",
        &json!({"x":[10],"delta":0.5,"r2":0.5}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([10.0]));
}
#[test]
fn clamp_exact() {
    let o = handle_op(
        "clamp",
        &json!({"x":[-5,0,5],"lower":-1,"upper":2}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([-1.0, 0.0, 2.0]));
    let o = handle_op(
        "clamp",
        &json!({"x":[1],"lower":1,"upper":1}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([1.0]));
}
#[test]
fn social_and_evasion_malformed_rejected() {
    assert!(handle_op(
        "social",
        &json!({"x":[],"g_best":[],"r1":0.5})
    )
    .is_err());
    for k in [json!(1.5), json!("2"), json!(true), json!(3), json!(0)] {
        assert!(
            handle_op(
                "social",
                &json!({"x":[0],"g_best":[1],"k":k,"r1":0.5})
            )
            .is_err(),
            "k={k}"
        );
    }
    assert!(handle_op(
        "social",
        &json!({"x":[0],"g_best":[1],"r1":1.5})
    )
    .is_err());
    assert!(handle_op(
        "social",
        &json!({"x":[0],"g_best":[1],"seed":1.5})
    )
    .is_err());
    assert!(handle_op(
        "social",
        &json!({"x":[1e308],"g_best":[-1e308],"k":2,"r1":1})
    )
    .is_err());
    assert!(handle_op(
        "evasion_delta",
        &json!({"t":1.5,"t_max":10})
    )
    .is_err());
    assert!(handle_op(
        "evasion_delta",
        &json!({"t":0,"t_max":0})
    )
    .is_err());
    assert!(handle_op(
        "evasion_delta",
        &json!({"t":0,"t_max":10,"alpha":"3"})
    )
    .is_err());
    assert!(handle_op(
        "evasion_delta",
        &json!({"t":-1,"t_max":10})
    )
    .is_err());
}
#[test]
fn predator_and_clamp_malformed_rejected() {
    assert!(handle_op(
        "predator",
        &json!({"x":[],"delta":0.5,"r2":0.5})
    )
    .is_err());
    assert!(handle_op(
        "predator",
        &json!({"x":[1],"delta":-0.5,"r2":0.5})
    )
    .is_err());
    assert!(handle_op(
        "predator",
        &json!({"x":[1e308],"delta":1,"r2":1})
    )
    .is_err());
    assert!(handle_op(
        "clamp",
        &json!({"x":[0],"lower":2,"upper":1})
    )
    .is_err());
    assert!(handle_op(
        "clamp",
        &json!({"x":[],"lower":0,"upper":1})
    )
    .is_err());
    assert!(handle_op(
        "clamp",
        &json!({"x":[0],"lower":"0","upper":1})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
