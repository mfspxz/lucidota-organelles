use ref_pathsig_sheaf::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn lead_lag_exact() {
    let v = handle_op("lead_lag", &json!({"path":[[1,2],[3,4]]})).unwrap();
    assert_eq!(
        v["path"],
        json!([
            [1.0, 2.0, 1.0, 2.0],
            [3.0, 4.0, 1.0, 2.0],
            [3.0, 4.0, 3.0, 4.0]
        ])
    );
    let v = handle_op("lead_lag", &json!({"path":[]})).unwrap();
    assert_eq!(v["path"], json!([]));
}
#[test]
fn signature_exact() {
    let v = handle_op("signature", &json!({"path":[[0,0],[1,2],[3,2]]})).unwrap();
    assert_eq!(v["level1"], json!([3.0, 2.0]));
    assert_eq!(v["level2"], json!([[2.0, 0.0], [2.0, 0.0]]));
    assert_eq!(v["signature_level1"], json!([3.0, 2.0]));
    assert_eq!(v["signature_level2"], json!([[2.0, 0.0], [4.0, 0.0]]));
    // nonzero origin: translation-invariant, kills sign mutant on path[0]
    let v = handle_op("signature", &json!({"path": [[1, 1], [2, 3], [4, 3]]})).unwrap();
    assert_eq!(v["level1"], json!([3.0, 2.0]));
    assert_eq!(v["level2"], json!([[2.0, 0.0], [2.0, 0.0]]));
    assert_eq!(v["signature_level2"], json!([[2.0, 0.0], [4.0, 0.0]]));
}
#[test]
fn energy_exact() {
    let v = handle_op("energy", &json!({"xi":[1,0],"M":[[1,0],[0,1]],"beta":1})).unwrap();
    close(v["energy"].as_f64().unwrap(), -0.8132616875182228);
    close(v["lse"].as_f64().unwrap(), 1.3132616875182228);
    close(v["softmax"][0].as_f64().unwrap(), 0.7310585786300049);
    close(v["softmax"][1].as_f64().unwrap(), 0.2689414213699951);
}
#[test]
fn validate_restriction_exact() {
    let v = handle_op(
        "validate_restriction",
        &json!({"node_dims":[2,3],"edge":[0,1],
        "src_map":[[1,0],[0,1]],"dst_map":[[1,0,0],[0,1,0]]}),
    )
    .unwrap();
    assert_eq!(v["valid"], json!(true));
    assert!(handle_op(
        "validate_restriction",
        &json!({"node_dims":[2,3],"edge":[0,1],
        "src_map":[[1]],"dst_map":[[1,0,0]]})
    )
    .is_err());
}
#[test]
fn defect_ragged_path_and_beta_zero_rejected() {
    assert!(handle_op("signature", &json!({"path":[[0,0],[1],[3,2]]})).is_err());
    assert!(handle_op("lead_lag", &json!({"path":[[0,0],[1]]})).is_err());
    assert!(handle_op("energy", &json!({"xi":[1,0],"M":[[1,0]],"beta":0})).is_err());
    assert!(handle_op("energy", &json!({"xi":[1,0],"M":[],"beta":1})).is_err());
    assert!(handle_op("energy", &json!({"xi":[1,0],"M":[[1]],"beta":1})).is_err());
}
#[test]
fn defect_validate_edge_and_dims_rejected_not_panic() {
    let base = |edge: serde_json::Value, dims: serde_json::Value| {
        json!({"node_dims":dims,"edge":edge,
        "src_map":[[1,0]],"dst_map":[[1,0,0]]})
    };
    assert!(handle_op("validate_restriction", &base(json!([0]), json!([2, 3]))).is_err());
    assert!(handle_op("validate_restriction", &base(json!([0, 9]), json!([2, 3]))).is_err());
    assert!(handle_op("validate_restriction", &base(json!([-1, 1]), json!([2, 3]))).is_err());
    assert!(handle_op("validate_restriction", &base(json!([0, 1]), json!([-2, 3]))).is_err());
    assert!(handle_op(
        "validate_restriction",
        &json!({"node_dims":[2,3],"edge":[0,1],
        "src_map":[[1,0],[1]],"dst_map":[[1,0,0],[1,0,0]]})
    )
    .is_err());
}
