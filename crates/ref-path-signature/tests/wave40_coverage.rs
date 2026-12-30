use ref_path_signature::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    // typo'd depth silently fell back to default 3
    assert!(handle_op("signature", &json!({"path":[[0,0],[1,1]],"depthh":1})).is_err());
    assert!(handle_op("normalize", &json!({"path":[[0,0],[1,1]],"dept":1})).is_err());
    for inp in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("signature", &inp).is_err(), "{inp}");
    }
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("nope", &json!({"path":[[0,0]]}))
            .unwrap_err()
            .code,
        "not_found"
    );
    // unknown op must be not_found even when path is also malformed
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn caps_enforced() {
    let path: Vec<_> = (0..100_001).map(|_| json!([0])).collect();
    assert!(handle_op("lead_lag", &json!({"path":path})).is_err());
    let wide: Vec<_> = vec![json!(vec![0; 100_001])];
    assert!(handle_op("lead_lag", &json!({"path":wide,"depth":1})).is_err());
}
#[test]
fn signature_work_cap() {
    // rows * signature-level size work must be bounded
    let path: Vec<_> = (0..10_000)
        .map(|_| json!([0, 0, 0, 0, 0, 0, 0, 0, 0, 0]))
        .collect();
    assert!(handle_op("signature", &json!({"path":path,"depth":3})).is_err());
}
#[test]
fn logsig_overflow_rejected_not_null() {
    // level2 overflows to inf, logsig inf-inf = NaN emitted as JSON null
    assert!(handle_op("logsig_level2", &json!({"path":[[0],[1e200],[2e200]]})).is_err());
    assert!(handle_op(
        "signature",
        &json!({"path":[[0],[1e200],[2e200]],"depth":1})
    )
    .is_err());
}
#[test]
fn negative_zero_normalized() {
    let o = handle_op("normalize", &json!({"path":[[-0.0,0.0],[-0.0,0.0]]})).unwrap();
    for row in o["path"].as_array().unwrap() {
        for v in row.as_array().unwrap() {
            assert!(
                v.as_f64().unwrap().is_sign_positive(),
                "normalize emitted -0.0"
            );
        }
    }
    let o = handle_op("lead_lag", &json!({"path":[[-0.0]]})).unwrap();
    assert!(o["path"][0][0].as_f64().unwrap().is_sign_positive());
    // default depth 3 preserved
    let o = handle_op("signature", &json!({"path":[[0,0],[1,1]]})).unwrap();
    assert_eq!(o["levels"].as_array().unwrap().len(), 3);
}
