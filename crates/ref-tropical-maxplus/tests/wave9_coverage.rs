use ref_tropical_maxplus::handle_op;
use serde_json::json;
#[test]
fn t_ops_exact() {
    let v = handle_op(
        "t_ops",
        &json!({"A":[[1,null],[0,2]],"B":[[2,1],[null,3]],
        "coeffs":[0,1],"x":[2,-1]}),
    )
    .unwrap();
    assert_eq!(v["t_add"], json!([2.0, 1.0, 0.0, 3.0]));
    assert_eq!(v["t_mul"], json!([3.0, null, null, 5.0]));
    assert_eq!(v["t_matmul"], json!([[3.0, 2.0], [2.0, 5.0]]));
    assert_eq!(v["t_polyval"], json!([3.0, 0.0]));
}
#[test]
fn network_eval_exact() {
    // h1 = relu(max(0+x, 1+x)+0)=1+x for x=2 ->3 ; out=relu(max(0+3)+(-1))=2
    let v = handle_op(
        "network_eval",
        &json!({"x":[2],"layers":[
        {"W":[[0],[1]],"b":[0,0]},{"W":[[0,0]],"b":[-1]}]}),
    )
    .unwrap();
    assert_eq!(v["output"], json!([2.0]));
    let v = handle_op(
        "network_eval",
        &json!({"x":[-5],"layers":[{"W":[[0]],"b":[0]}]}),
    )
    .unwrap();
    assert_eq!(v["output"], json!([0.0]));
}
#[test]
fn linear_regions_exact() {
    let v = handle_op(
        "linear_regions",
        &json!({"W":[1,-1,0],"b":[0,0,1],"x_range":[-2,2]}),
    )
    .unwrap();
    assert_eq!(v["breakpoints"], json!([-1.0, 0.0, 1.0]));
}
#[test]
fn verify_bound_exact() {
    let inp = json!({"layers":[{"W":[[0]],"b":[0]}],"x_min":-1,"x_max":2,"y_bound":2});
    let v = handle_op("verify_bound", &inp).unwrap();
    assert_eq!(v["within_bound"], json!(true));
    assert_eq!(v["candidates"], json!([-1.0, 2.0]));
    let mut inp2 = inp.clone();
    inp2["y_bound"] = json!(1);
    assert_eq!(
        handle_op("verify_bound", &inp2).unwrap()["within_bound"],
        json!(false)
    );
}
#[test]
fn defect_linear_regions_rejected_not_panic() {
    assert!(handle_op("linear_regions", &json!({"W":[1],"b":[0],"x_range":[1]})).is_err());
    assert!(handle_op(
        "linear_regions",
        &json!({"W":[1,2],"b":[0],"x_range":[-1,1]})
    )
    .is_err());
    assert!(handle_op("linear_regions", &json!({"W":[1],"b":[0],"x_range":[2,-2]})).is_err());
}
#[test]
fn defect_shapes_rejected_not_panic() {
    assert!(handle_op(
        "verify_bound",
        &json!({"layers":[],"x_min":0,"x_max":1,"y_bound":1})
    )
    .is_err());
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[1,2]],"B":[[1]],"coeffs":[0],"x":[1]})
    )
    .is_err());
    assert!(handle_op(
        "t_ops",
        &json!({"A":[[1],[2,3]],"B":[[1],[1]],"coeffs":[0],"x":[1]})
    )
    .is_err());
    assert!(handle_op(
        "network_eval",
        &json!({"x":[1,2],"layers":[{"W":[[0]],"b":[0,0]}]})
    )
    .is_err());
}
