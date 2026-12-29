use ref_state_space::handle_op;
use serde_json::json;
#[test]
fn step_exact() {
    let o = handle_op(
        "step",
        &json!({"h":[1],"x":[2],"A":[[0.5]],"B":[[1]],"C":[[3]]}),
    )
    .unwrap();
    assert_eq!(o, json!({"h_new":[2.5],"y":[7.5]}));
}
#[test]
fn sequential_exact() {
    let o = handle_op(
        "sequential",
        &json!({"x_seq":[[1],[1]],"A":[[0.5]],"B":[[1]],"C":[[1]],"h0":[0]}),
    )
    .unwrap();
    assert_eq!(o["Y"], json!([[1.0], [1.5]]));
}
#[test]
fn semiseparable_exact() {
    let o = handle_op(
        "semiseparable",
        &json!({"A_seq":[[[2]],[[3]]],"B_seq":[[[1]],[[1]]],"C_seq":[[[1]],[[1]]]}),
    )
    .unwrap();
    assert_eq!(o["M"], json!([[1.0, 0.0], [3.0, 1.0]]));
}
#[test]
fn parallel_and_duality_exact() {
    let o = handle_op("parallel", &json!({"x_seq":[[1],[1]],"A_seq":[[[0.5]],[[0.5]]],"B_seq":[[[1]],[[1]]],"C_seq":[[[1]],[[1]]]})).unwrap();
    assert_eq!(o["Y"], json!([[1.0], [1.5]]));
    let o = handle_op(
        "verify_duality",
        &json!({"x_seq":[[1],[1]],"A":[[0.5]],"B":[[1]],"C":[[1]]}),
    )
    .unwrap();
    assert_eq!(o["max_err"], json!(0.0));
    assert_eq!(o["passed"], json!(true));
    assert_eq!(o["Y_seq"], o["Y_par"]);
}
#[test]
fn step_and_sequential_malformed_rejected() {
    assert!(handle_op(
        "step",
        &json!({"h":[1,2],"x":[1],"A":[[1]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op(
        "step",
        &json!({"h":[1],"x":[1,2],"A":[[1]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op(
        "step",
        &json!({"h":[1],"x":[1],"A":[[1,0]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op("step", &json!({"h":[],"x":[],"A":[],"B":[],"C":[]})).is_err());
    assert!(handle_op(
        "sequential",
        &json!({"x_seq":[],"A":[[1]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op(
        "sequential",
        &json!({"x_seq":[[1],[1,2]],"A":[[1]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op(
        "sequential",
        &json!({"x_seq":[[1]],"A":[[1]],"B":[[1]],"C":[[1]],"h0":[0,0]})
    )
    .is_err());
}
#[test]
fn semisep_parallel_verify_malformed_rejected() {
    assert!(handle_op(
        "semiseparable",
        &json!({"A_seq":[[[1]]],"B_seq":[[[1]],[[1]]],"C_seq":[[[1]]]})
    )
    .is_err());
    assert!(handle_op("semiseparable", &json!({"A_seq":[],"B_seq":[],"C_seq":[]})).is_err());
    assert!(handle_op(
        "semiseparable",
        &json!({"A_seq":[[[1,0],[0,1]]],"B_seq":[[[1,0]]],"C_seq":[[[1,0]]]})
    )
    .is_err());
    assert!(handle_op(
        "semiseparable",
        &json!({"A_seq":[[[1]]],"B_seq":[[[1,0]]],"C_seq":[[[1]]]})
    )
    .is_err());
    assert!(handle_op(
        "parallel",
        &json!({"x_seq":[[1]],"A_seq":[[[1]],[[1]]],"B_seq":[[[1]],[[1]]],"C_seq":[[[1]],[[1]]]})
    )
    .is_err());
    assert!(handle_op(
        "parallel",
        &json!({"x_seq":[[1,2]],"A_seq":[[[1]]],"B_seq":[[[1]]],"C_seq":[[[1]]]})
    )
    .is_err());
    assert!(handle_op(
        "verify_duality",
        &json!({"x_seq":[[1]],"A":[[1]],"B":[[1]],"C":[[1]],"tol":-1})
    )
    .is_err());
    assert!(handle_op(
        "verify_duality",
        &json!({"x_seq":[[1]],"A":[[1]],"B":[[1]],"C":[[1]],"h0":[1]})
    )
    .is_err());
    assert!(handle_op(
        "verify_duality",
        &json!({"x_seq":[],"A":[[1]],"B":[[1]],"C":[[1]]})
    )
    .is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
