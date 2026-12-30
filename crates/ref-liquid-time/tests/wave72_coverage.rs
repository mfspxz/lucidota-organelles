use ref_liquid_time::{handle_op, manifest};
use serde_json::json;
fn approx(a: &serde_json::Value, b: f64) {
    assert!((a.as_f64().unwrap() - b).abs() < 1e-9, "{a} vs {b}");
}
#[test]
fn valid_sigmoid_step_forward() {
    let o = handle_op("sigmoid", &json!({"x":[0.0]})).unwrap();
    approx(&o["y"][0], 0.5);
    let s = handle_op(
        "step",
        &json!({"x":[0.0],"I":[1.0],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[2.0],"dt":0.1}),
    )
    .unwrap();
    approx(&s["x_new"][0], 0.1);
    approx(&s["tau_sys"], 1.0 / 1.5);
    let f = handle_op(
        "forward",
        &json!({"I_seq":[[1.0]],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[2.0]}),
    )
    .unwrap();
    approx(&f["X"][0][0], 0.1);
}
#[test]
fn defect_manifest_schemas_and_ignored_fields() {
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
    let fwd = &m["contracts"][3]["input_schema"]["properties"];
    assert!(fwd.get("dt").is_some() && fwd.get("x0").is_some());
    let e = handle_op("init", &json!({"bogus":1})).unwrap_err();
    assert!(e.message.contains("unknown field"), "{}", e.message);
    assert!(handle_op(
        "forward",
        &json!({"I_seq":[[1.0]],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[2.0],"x":"bad"})
    )
    .is_err());
    assert!(handle_op(
        "forward",
        &json!({"I_seq":[[1.0]],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[2.0],"I":7})
    )
    .is_err());
}
#[test]
fn defect_exact_integer_bound() {
    let big = 9007199254740993u64;
    assert!(handle_op("sigmoid", &json!({"x":[big]})).is_err());
    assert!(handle_op(
        "step",
        &json!({"x":[0.0],"I":[1.0],"W":[[0.0,0.0]],"b":[0.0],"tau":big,"A":[0.0]})
    )
    .is_err());
    assert!(handle_op("sigmoid", &json!({"x":[9007199254740992u64]})).is_ok());
}
#[test]
fn defect_x0_not_masked_by_malformed_sequence() {
    // Optional x0 shape validated before I_seq/W/tau/A, so a mistyped
    // x0 is never masked by a malformed required field. (Gate NaN
    // rejection on cancelling overflow is pinned wave41 semantics and
    // is preserved, not "fixed".)
    let e = handle_op(
        "forward",
        &json!({"I_seq":"bad","W":[],"b":[],"tau":1.0,"A":[0.0],"x0":"bad"}),
    )
    .unwrap_err();
    assert!(e.message.contains("x0"), "{}", e.message);
    let e = handle_op(
        "forward",
        &json!({"I_seq":[[1.0]],"W":[[0.0,0.0]],"b":[0.0],"tau":"bad","A":[0.0],"x0":[1.0,2.0]}),
    )
    .unwrap_err();
    assert!(e.message.contains("x0"), "{}", e.message);
}
#[test]
fn defect_step_cancelling_overflow() {
    // f=1, bracket = 1e308 + 1e308 overflows, but dt*bracket + x = 0 exactly.
    let s = handle_op("step", &json!({"x":[-1e308],"I":[1.0],"W":[[0.0,0.0]],"b":[100.0],"tau":1e308,"A":[1e308],"dt":0.5})).unwrap();
    approx(&s["x_new"][0], 0.0);
}
#[test]
fn guard_sigmoid_extremes_and_defaults() {
    let o = handle_op("sigmoid", &json!({"x":[1000.0,-1000.0]})).unwrap();
    assert_eq!(o["y"], json!([1.0, 0.0]));
    let f = handle_op(
        "forward",
        &json!({"I_seq":[[0.0]],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[0.0],"x0":[3.0]}),
    )
    .unwrap();
    assert!(f["X"][0][0].as_f64().unwrap() < 3.0);
}
