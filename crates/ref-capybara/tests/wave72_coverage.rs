use ref_capybara::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_social_predator_clamp_evasion() {
    let o = handle_op("social", &json!({"x":[0.0],"g_best":[2.0],"k":1,"r1":0.5})).unwrap();
    assert_eq!(o["x"], json!([1.0]));
    let p = handle_op("predator", &json!({"x":[2.0],"delta":1.0,"r2":1.0})).unwrap();
    assert_eq!(p["x"], json!([4.0]));
    let c = handle_op(
        "clamp",
        &json!({"x":[-5.0,0.5,9.0],"lower":0.0,"upper":1.0}),
    )
    .unwrap();
    assert_eq!(c["x"], json!([0.0, 0.5, 1.0]));
    let e = handle_op("evasion_delta", &json!({"t":0,"t_max":10})).unwrap();
    assert_eq!(e["delta"], json!(1.0));
}
#[test]
fn defect_manifest_schemas_closed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert!(c["input_schema"]["properties"].is_object(), "{}", c["op"]);
    }
    let s = &m["contracts"][0]["input_schema"]["properties"];
    assert!(s.get("k").is_some() && s.get("r1").is_some() && s.get("seed").is_some());
}
#[test]
fn defect_exact_integer_bound() {
    let big = 9007199254740993u64;
    assert!(handle_op("social", &json!({"x":[big],"g_best":[0.0],"r1":0.0})).is_err());
    assert!(handle_op("evasion_delta", &json!({"t":big,"t_max":big})).is_err());
    assert!(handle_op("clamp", &json!({"x":[0.0],"lower":0.0,"upper":big})).is_err());
}
#[test]
fn defect_social_cancelling_overflow() {
    let o = handle_op(
        "social",
        &json!({"x":[1e308],"g_best":[-1e308],"k":1,"r1":0.5}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([0.0]));
}
#[test]
fn defect_optionals_not_masked_and_cap_from_shape() {
    let e = handle_op("social", &json!({"x":"bad","g_best":[1.0],"k":"x"})).unwrap_err();
    assert!(e.message.contains('k'), "{}", e.message);
    let e = handle_op("social", &json!({"x":"bad","g_best":[1.0],"r1":"x"})).unwrap_err();
    assert!(e.message.contains("r1"), "{}", e.message);
    let e = handle_op("predator", &json!({"x":"bad","delta":"x"})).unwrap_err();
    assert!(e.message.contains("delta"), "{}", e.message);
    let e = handle_op("evasion_delta", &json!({"delta_max":"x"})).unwrap_err();
    assert!(e.message.contains("delta_max"), "{}", e.message);
    let x: Vec<_> = vec![json!(0.0); 100_001];
    let e = handle_op("social", &json!({"x":x,"g_best":["x"],"r1":0.5})).unwrap_err();
    assert!(
        e.message.contains("100000") || e.message.contains("dimension"),
        "{}",
        e.message
    );
}
#[test]
fn guard_identity_and_schedule_clamp() {
    let p = handle_op("predator", &json!({"x":[2.0,-3.0],"delta":5.0,"r2":0.5})).unwrap();
    assert_eq!(p["x"], json!([2.0, -3.0]));
    let e = handle_op(
        "evasion_delta",
        &json!({"t":20,"t_max":10,"delta_max":2.0,"alpha":0.0}),
    )
    .unwrap();
    assert_eq!(e["delta"], json!(2.0));
    let s = handle_op("social", &json!({"x":[1.0],"g_best":[1.0],"seed":42})).unwrap();
    assert!(s["r1"].as_f64().unwrap() >= 0.0);
}
