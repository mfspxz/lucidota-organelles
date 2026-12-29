use ref_liquid_time::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn step_inp() -> serde_json::Value {
    json!({"x":[1],"I":[0],"W":[[0,0]],"b":[0],"tau":2,"A":[4],"dt":0.1})
}
#[test]
fn sigmoid_exact() {
    let o = handle_op("sigmoid", &json!({"x":[0,1,-1,2]})).unwrap();
    let y = o["y"].as_array().unwrap();
    approx(y[0].as_f64().unwrap(), 0.5);
    approx(y[1].as_f64().unwrap(), 0.7310585786300049);
    approx(y[2].as_f64().unwrap(), 0.2689414213699951);
    approx(y[3].as_f64().unwrap(), 0.8807970779778823);
    let o = handle_op("sigmoid", &json!({"x":[1000,-1000]})).unwrap();
    assert_eq!(o["y"], json!([1.0, 0.0]));
}
#[test]
fn gate_exact() {
    let o = handle_op("f", &json!({"x":[1],"I":[2],"W":[[1,0.5]],"b":[0]})).unwrap();
    approx(o["f"][0].as_f64().unwrap(), 0.8807970779778823);
    let o = handle_op(
        "f",
        &json!({"x":[1,2],"I":[3],"W":[[1,0,0],[0,1,1]],"b":[0,-5]}),
    )
    .unwrap();
    approx(o["f"][0].as_f64().unwrap(), 0.7310585786300049);
    approx(o["f"][1].as_f64().unwrap(), 0.5);
}
#[test]
fn step_exact() {
    let o = handle_op("step", &step_inp()).unwrap();
    approx(o["x_new"][0].as_f64().unwrap(), 1.1);
    approx(o["tau_sys"].as_f64().unwrap(), 1.0);
}
#[test]
fn forward_exact() {
    let mut inp = step_inp();
    inp["x0"] = json!([1]);
    inp["I_seq"] = json!([[0], [0], [0]]);
    let o = handle_op("forward", &inp).unwrap();
    approx(o["X"][0][0].as_f64().unwrap(), 1.1);
    approx(o["X"][1][0].as_f64().unwrap(), 1.1900000000000002);
    approx(o["X"][2][0].as_f64().unwrap(), 1.2710000000000001);
    assert_eq!(o["tau_sys_seq"], json!([1.0, 1.0, 1.0]));
    inp["x0"] = json!([1]);
    inp["I_seq"] = json!([[0]]);
    let o = handle_op("forward", &inp).unwrap();
    approx(o["X"][0][0].as_f64().unwrap(), 1.1);
    assert!(handle_op("init", &json!({})).is_err());
}
#[test]
fn sigmoid_gate_malformed_rejected() {
    assert!(handle_op("sigmoid", &json!({"x":[]})).is_err());
    assert!(handle_op("sigmoid", &json!({"x":["1"]})).is_err());
    assert!(handle_op("sigmoid", &json!({})).is_err());
    let ok = json!({"x":[1],"I":[2],"W":[[1,0.5]],"b":[0]});
    for (k, v) in [
        ("x", json!([])),
        ("I", json!([])),
        ("W", json!([])),
        ("W", json!([[1]])),
        ("W", json!([[1, 0, 0]])),
        ("W", json!([[1, 0], [0, 1]])),
        ("b", json!([])),
        ("b", json!([0, 0])),
        ("x", json!([1, 2])),
    ] {
        let mut inp = ok.clone();
        inp[k] = v;
        assert!(handle_op("f", &inp).is_err(), "{k}");
    }
}
#[test]
fn step_forward_malformed_rejected() {
    for (k, v) in [
        ("tau", json!(0)),
        ("tau", json!(-1)),
        ("tau", json!("2")),
        ("dt", json!(0)),
        ("dt", json!(-0.1)),
        ("dt", json!("0.1")),
        ("A", json!([])),
        ("A", json!([4, 4])),
        ("x", json!([])),
        ("W", json!([[0]])),
        ("b", json!([0, 0])),
    ] {
        let mut inp = step_inp();
        inp[k] = v;
        assert!(handle_op("step", &inp).is_err(), "{k}");
    }
    let mut inp = step_inp();
    inp["I_seq"] = json!([]);
    assert!(handle_op("forward", &inp).is_err());
    inp["I_seq"] = json!([[0], [0, 0]]);
    assert!(handle_op("forward", &inp).is_err());
    inp["I_seq"] = json!([[0]]);
    inp["x0"] = json!([1, 2]);
    assert!(handle_op("forward", &inp).is_err());
    inp["x0"] = json!([]);
    assert!(handle_op("forward", &inp).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
