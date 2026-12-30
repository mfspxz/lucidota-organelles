use ref_ttt_linear::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    // typo'd eta silently fell back to default 0.01
    assert!(handle_op("step", &json!({"W":[[1,2],[3,4]],"x":[1,1],"etaa":0.5})).is_err());
    assert!(handle_op("loss", &json!({"W":[[1]],"x":[1],"targett":[0]})).is_err());
    // sequence silently ignored a target field
    assert!(handle_op("sequence", &json!({"W0":[[0]],"x_seq":[[1]],"target":[0]})).is_err());
    assert!(handle_op("sequence", &json!({"W0":[[0]],"x_seq":[[1]],"etaa":0.5})).is_err());
    for inp in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("loss", &inp).is_err(), "{inp}");
    }
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    // init is a known-but-unported op: stays rejected, not not_found
    assert_eq!(handle_op("init", &json!({})).unwrap_err().code, "rejected");
}
#[test]
fn caps_enforced() {
    let x: Vec<_> = vec![json!(1); 100_001];
    let w = vec![x.clone()];
    assert!(handle_op("loss", &json!({"W":w,"x":x})).is_err());
    let seq: Vec<_> = vec![json!([1]); 100_001];
    assert!(handle_op("sequence", &json!({"W0":[[0]],"x_seq":seq})).is_err());
}
#[test]
fn negative_zero_normalized() {
    // residual -1, x=0 => grad entry 2*(-1)*0 = -0.0 must emit +0.0
    let o = handle_op("grad", &json!({"W":[[1]],"x":[0],"target":[1]})).unwrap();
    let v = o["grad"][0][0].as_f64().unwrap();
    assert_eq!(v, 0.0);
    assert!(v.is_sign_positive(), "grad emitted -0.0");
    let o = handle_op("loss", &json!({"W":[[0]],"x":[0],"target":[0]})).unwrap();
    assert!(o["loss"].as_f64().unwrap().is_sign_positive());
}
#[test]
fn eta_negative_zero_and_default_preserved() {
    let o = handle_op("step", &json!({"W":[[1,2],[3,4]],"x":[1,1],"eta":-0.0})).unwrap();
    assert_eq!(o["W"], json!([[1.0, 2.0], [3.0, 4.0]]));
}
#[test]
fn sequence_unknown_and_shape_still_exact() {
    let o = handle_op(
        "sequence",
        &json!({"W0":[[0,0],[0,0]],"x_seq":[[1,2]],"eta":0.01}),
    )
    .unwrap();
    assert_eq!(o["H"], json!([[0.1, 0.2]]));
}
