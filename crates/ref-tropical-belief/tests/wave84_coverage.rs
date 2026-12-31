use ref_tropical_belief::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_preserved() {
    let r = handle_op(
        "t_ops",
        &json!({"A":[[1.0]],"B":[[2.0]],"coeffs":[0.0],"x":[1.0]}),
    )
    .unwrap();
    assert_eq!(r["t_mul"], json!([3.0]));
}
#[test]
fn guard_null_neg_inf() {
    let r = handle_op(
        "t_ops",
        &json!({"A":[[null]],"B":[[2.0]],"coeffs":[0.0],"x":[1.0]}),
    )
    .unwrap();
    assert_eq!(r["t_mul"], json!([null]));
}
#[test]
fn defect_schema_closed_required_match() {
    for c in manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    let t = m.contracts.iter().find(|c| c.op == "t_ops").unwrap();
    let req = t.input_schema["required"].as_array().unwrap();
    assert!(req.iter().any(|v| v == "coeffs") && req.iter().any(|v| v == "x"));
}
#[test]
fn defect_echo_and_identity_control() {
    let k = "x".repeat(5000);
    assert!(
        handle_op(
            "t_ops",
            &json!({"A":[[1.0]],"B":[[1.0]],"coeffs":[0.0],"x":[1.0],k:1})
        )
        .unwrap_err()
        .message
        .len()
            < 200
    );
    assert!(
        handle_op(&"y".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    assert!(handle_op(
        "tree_metrics",
        &json!({"nodes":{"a\u{1}":[0.0,0.0],"b":[1.0,0.0]},"edges":[["a\u{1}","b"]],"root":"b"})
    )
    .is_err());
}
#[test]
fn defect_exact_integer_not_rounded() {
    let big = 9007199254740993u64;
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[big]],"B":[[0.0]],"coeffs":[0.0],"x":[1.0]})
    )
    .is_err());
    assert!(handle_op(
        "bayes",
        &json!({"prior":[0.5],"likelihood":[0.5],"false_positive":0.1,"log_vals":[big]})
    )
    .is_err());
}
#[test]
fn defect_matmul_work_budget() {
    let row = vec![0.0; 512];
    let m = vec![row; 512];
    assert!(handle_op(
        "t_ops",
        &json!({"A":m.clone(),"B":m,"coeffs":[0.0],"x":[1.0]})
    )
    .is_err());
}
