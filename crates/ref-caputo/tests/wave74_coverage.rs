use ref_caputo::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved74() {
    assert!(
        (handle_op("gamma", &json!({"z":5})).unwrap()["gamma"]
            .as_f64()
            .unwrap()
            - 24.0)
            .abs()
            < 1e-12
    );
    let o = handle_op("decay", &json!({"t":[1],"alpha":1})).unwrap();
    assert!((o["decay"][0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let o = handle_op(
        "ssm_step",
        &json!({"h_history":[[1]],"x":[2],"alpha":1,"A":[[1]],"B":[[1]],"C":[[1]]}),
    )
    .unwrap();
    assert_eq!(o["h_new"], json!([3.0]));
}
#[test]
fn manifest_schemas_closed74() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let by = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert!(by("decay")["properties"].get("scale").is_some());
    assert!(by("ssm_step")["properties"].get("dt").is_some());
}
#[test]
fn exact_integer74() {
    assert!(handle_op("decay", &json!({"t":[9007199254740993u64],"alpha":2})).is_err());
    assert!(handle_op(
        "decay",
        &json!({"t":[1],"alpha":1,"scale":9007199254740993u64})
    )
    .is_err());
    assert!(handle_op("ssm_step", &json!({"h_history":[[1]],"x":[2],"alpha":1,"A":[[1]],"B":[[1]],"C":[[1]],"dt":9007199254740993u64})).is_err());
    assert!(handle_op(
        "derivative",
        &json!({"f":[0,9007199254740993u64],"t":[0,1],"alpha":0.5})
    )
    .is_err());
}
#[test]
fn optional_first_masking74() {
    let e = handle_op("decay", &json!({"t":["a"],"alpha":1,"scale":"x"})).unwrap_err();
    assert!(e.message.contains("scale"), "{}", e.message);
    let e = handle_op("ssm_step", &json!({"h_history":"x","dt":"y"})).unwrap_err();
    assert!(e.message.contains("dt"), "{}", e.message);
    let e = handle_op("derivative", &json!({"f":["a"],"t":[0,1],"alpha":"x"})).unwrap_err();
    assert!(e.message.contains("alpha"), "{}", e.message);
}
#[test]
fn intermediate_overflow_underflow74() {
    // slope numerator overflowed although slope and result are finite
    let o = handle_op(
        "derivative",
        &json!({"f":[-1e308,1e308],"t":[0,1e308],"alpha":0.5}),
    )
    .unwrap();
    let d = o["derivative"][1].as_f64().unwrap();
    assert!(d.is_finite() && d > 1e154 && d < 2e154, "{d}");
    // scale*pow overflowed before division by gamma(alpha)
    let o = handle_op("decay", &json!({"t":[10],"alpha":170,"scale":1e308})).unwrap();
    let v = o["decay"][0].as_f64().unwrap();
    assert!(v.is_finite() && v > 1e172 && v < 1e173, "{v}");
    // tiny decay weight swamped by +1e-30 epsilon: single history weight must normalize to 1
    let o = handle_op(
        "ssm_step",
        &json!({"h_history":[[1]],"x":[2],"alpha":0.001,"A":[[1]],"B":[[1]],"C":[[1]],"dt":1e308}),
    )
    .unwrap();
    assert!(
        (o["h_new"][0].as_f64().unwrap() - 3.0).abs() < 1e-9,
        "{}",
        o["h_new"]
    );
}
#[test]
fn guard_property74() {
    let o = handle_op("decay", &json!({"t":[1],"alpha":1,"scale":-0.0})).unwrap();
    assert!(o["decay"][0].as_f64().unwrap().is_sign_positive());
    assert!(handle_op("gamma", &json!({"z":0})).is_err());
    assert!(handle_op("gamma", &json!({"z":-2})).is_err());
    let o = handle_op("derivative", &json!({"f":[7,7,7],"t":[0,1,3],"alpha":0.25})).unwrap();
    assert_eq!(o["derivative"], json!([0.0, 0.0, 0.0]));
}
