use ref_path_signature::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_leadlag_signature_logsig_normalize() {
    let o = handle_op("lead_lag", &json!({"path":[[0.0],[1.0]]})).unwrap();
    assert_eq!(o["path"], json!([[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]));
    let s = handle_op(
        "signature",
        &json!({"path":[[0.0,0.0],[1.0,2.0]],"depth":2}),
    )
    .unwrap();
    assert_eq!(s["signature_level1"], json!([1.0, 2.0]));
    let n = handle_op("normalize", &json!({"path":[[1.0],[3.0]]})).unwrap();
    assert_eq!(n["total_variation"], json!(2.0));
    assert_eq!(n["path"], json!([[0.0], [1.0]]));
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
        assert!(
            c["input_schema"]["properties"].get("depth").is_some(),
            "{}",
            c["op"]
        );
    }
}
#[test]
fn defect_exact_integer_bound() {
    assert!(handle_op("lead_lag", &json!({"path":[[9007199254740993u64]]})).is_err());
    assert!(handle_op("lead_lag", &json!({"path":[[9007199254740992u64]]})).is_ok());
}
#[test]
fn defect_normalize_intermediate_overflow() {
    let n = handle_op("normalize", &json!({"path":[[0.0],[1e200]]})).unwrap();
    assert_eq!(n["total_variation"], json!(1e200));
    assert_eq!(n["path"], json!([[0.0], [1.0]]));
    let n = handle_op("normalize", &json!({"path":[[0.0,0.0],[3e200,4e200]]})).unwrap();
    assert!((n["total_variation"].as_f64().unwrap() / 5e200 - 1.0).abs() < 1e-12);
    assert!((n["path"][1][0].as_f64().unwrap() - 0.6).abs() < 1e-12);
}
#[test]
fn defect_level2_budget_and_depth_scoping() {
    let row = vec![json!(0.0); 2000];
    let e = handle_op("logsig_level2", &json!({"path":[row.clone(),row.clone()]})).unwrap_err();
    assert!(
        e.message.contains("cap") || e.message.contains("budget"),
        "{}",
        e.message
    );
    assert!(handle_op("signature", &json!({"path":[row.clone(),row],"depth":1})).is_err());
    let row100 = vec![json!(0.0); 100];
    assert!(handle_op("lead_lag", &json!({"path":[row100.clone()],"depth":10})).is_ok());
    assert!(handle_op("normalize", &json!({"path":[row100],"depth":10})).is_ok());
    let mut rows: Vec<_> = (0..100_000).map(|_| json!([0.0])).collect();
    rows.push(json!(["x"]));
    let e = handle_op("lead_lag", &json!({"path":rows})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
#[test]
fn guard_single_point_and_constant_path() {
    let s = handle_op("signature", &json!({"path":[[1.0,2.0]],"depth":2})).unwrap();
    assert_eq!(s["signature_level1"], json!([0.0, 0.0]));
    let n = handle_op("normalize", &json!({"path":[[1.0],[1.0]]})).unwrap();
    assert_eq!(n["total_variation"], json!(0.0));
    assert_eq!(n["path"], json!([[0.0], [0.0]]));
    let l = handle_op(
        "logsig_level2",
        &json!({"path":[[0.0,0.0],[1.0,0.0],[1.0,1.0]]}),
    )
    .unwrap();
    assert_eq!(
        l["logsig"][0][1].as_f64().unwrap(),
        -l["logsig"][1][0].as_f64().unwrap()
    );
}
