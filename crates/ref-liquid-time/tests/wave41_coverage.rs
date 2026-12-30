use ref_liquid_time::handle_op;
use serde_json::json;
fn step_inp() -> serde_json::Value {
    json!({"x":[1],"I":[0],"W":[[0,0]],"b":[0],"tau":2,"A":[4],"dt":0.1})
}
#[test]
fn unknown_fields_rejected_all_ops() {
    assert!(handle_op("sigmoid", &json!({"x":[0],"dt":0.1})).is_err());
    assert!(handle_op("f", &json!({"x":[1],"I":[2],"W":[[1,0.5]],"b":[0],"tau":2})).is_err());
    let mut v = step_inp();
    v["x0"] = json!([1]);
    assert!(handle_op("step", &v).is_err());
    let mut v = step_inp();
    v["I_seq"] = json!([[0]]);
    v["dtt"] = json!(0.2);
    assert!(handle_op("forward", &v).is_err());
    // Typo'd dt silently fell back to the 0.1 default.
    let mut v = step_inp();
    v.as_object_mut().unwrap().remove("dt");
    v["dtt"] = json!(0.5);
    assert!(handle_op("step", &v).is_err());
}
#[test]
fn unknown_op_not_found_dt_scoped() {
    assert_eq!(
        handle_op("nope", &json!({"dt":"x"})).unwrap_err().code,
        "not_found"
    );
    assert!(handle_op("sigmoid", &json!({"x":[0],"dt":"x"})).is_err());
    assert_eq!(handle_op("init", &json!({})).unwrap_err().code, "rejected");
    for op in ["sigmoid", "f", "step", "forward"] {
        assert!(handle_op(op, &json!([])).is_err(), "{op}");
    }
}
#[test]
fn caps_rejected() {
    let x: Vec<i64> = vec![0; 100_001];
    assert!(handle_op("sigmoid", &json!({"x":x})).is_err());
    let seq: Vec<Vec<i64>> = vec![vec![0]; 100_001];
    let mut v = step_inp();
    v["I_seq"] = json!(seq);
    assert!(handle_op("forward", &v).is_err());
}
#[test]
fn forward_work_cap_rejected() {
    // hidden=100, input=100, seq=1000: work 1000*100*200 = 20M > 10M cap.
    let w: Vec<Vec<i64>> = vec![vec![0; 200]; 100];
    let seq: Vec<Vec<i64>> = vec![vec![0; 100]; 1000];
    let v = json!({"I_seq":seq,"W":w,"b":vec![0;100],"tau":2,"A":vec![0;100],"dt":0.1});
    assert!(handle_op("forward", &v).is_err());
}
#[test]
fn gate_nan_rejected_not_null() {
    // inf + (-inf) preactivation -> sigmoid(NaN) -> JSON null before.
    assert!(handle_op("f", &json!({"x":[2],"I":[2],"W":[[1e308,-1e308]],"b":[0]})).is_err());
    let mut v = step_inp();
    v["x"] = json!([2]);
    v["I"] = json!([2]);
    v["W"] = json!([[1e308, -1e308]]);
    assert!(handle_op("step", &v).is_err());
    // Saturating inf preactivation is the sigmoid limit: preserved.
    let o = handle_op("f", &json!({"x":[2],"I":[0],"W":[[1e308,0]],"b":[0]})).unwrap();
    assert_eq!(o["f"], json!([1.0]));
}
#[test]
fn defaults_preserved() {
    let mut v = step_inp();
    v.as_object_mut().unwrap().remove("dt");
    let o = handle_op("step", &v).unwrap();
    assert!((o["x_new"][0].as_f64().unwrap() - 1.1).abs() < 1e-12);
    let mut v = step_inp();
    v["I_seq"] = json!([[0]]);
    let o = handle_op("forward", &v).unwrap(); // x0 absent = zeros
    assert!((o["X"][0][0].as_f64().unwrap() - 0.2).abs() < 1e-12);
    assert_eq!(
        handle_op("sigmoid", &json!({"x":[-0.0]})).unwrap()["y"],
        json!([0.5])
    );
}
