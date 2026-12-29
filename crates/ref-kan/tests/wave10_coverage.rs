use ref_kan::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
fn row(v: &serde_json::Value, key: &str) -> Vec<f64> {
    v[key][0]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
}
#[test]
fn basis_exact() {
    let v = handle_op("basis", &json!({"x":[-1],"grid":[-1,0,1],"k":3})).unwrap();
    assert_eq!(row(&v, "basis"), vec![1.0, 0.0, 0.0, 0.0]);
    let v = handle_op("basis", &json!({"x":[0],"grid":[-1,0,1],"k":3})).unwrap();
    assert_eq!(row(&v, "basis"), vec![0.0, 0.5, 0.5, 0.0]);
    let v = handle_op("basis", &json!({"x":[0.5],"grid":[-1,0,1],"k":3})).unwrap();
    let r = row(&v, "basis");
    close(r[1], 0.125);
    close(r[2], 0.625);
    close(r[3], 0.25);
    close(r.iter().sum(), 1.0);
}
#[test]
fn basis_right_endpoint_partition_of_unity() {
    // x == grid max: order-1 endpoint fix was lost in Cox-de Boor recursion,
    // giving an all-zero row (sum 0) inside the grid range.
    let v = handle_op("basis", &json!({"x":[1],"grid":[-1,0,1],"k":3})).unwrap();
    assert_eq!(row(&v, "basis"), vec![0.0, 0.0, 0.0, 1.0]);
    let v = handle_op("basis", &json!({"x":[2],"grid":[-1,0,1],"k":3})).unwrap();
    close(row(&v, "basis").iter().sum(), 0.0);
}
#[test]
fn basis_k1_k2_exact() {
    let v = handle_op("basis", &json!({"x":[-0.5,0.5],"grid":[-1,0,1],"k":1})).unwrap();
    assert_eq!(v["basis"], json!([[1.0, 0.0], [0.0, 1.0]]));
    let v = handle_op("basis", &json!({"x":[0],"grid":[-1,0,1],"k":2})).unwrap();
    assert_eq!(row(&v, "basis"), vec![0.0, 1.0, 0.0]);
}
#[test]
fn layer_and_forward_exact() {
    // x=0 basis [0,.5,.5,0]; weights pick 2*basis[1] = 1
    let v = handle_op(
        "layer",
        &json!({"x":[[0]],"grid":[-1,0,1],"k":3,
        "spline_weights":[[[0,2,0,0]]]}),
    )
    .unwrap();
    close(v["output"][0][0].as_f64().unwrap(), 1.0);
    let layer = json!({"grid":[-1,0,1],"k":3,"spline_weights":[[[0,2,0,0]]]});
    let v = handle_op("forward", &json!({"x":[[0]],"layers":[layer]})).unwrap();
    close(v["output"][0][0].as_f64().unwrap(), 1.0);
}
#[test]
fn init_layer_exact() {
    let v = handle_op(
        "init_layer",
        &json!({"n_in":2,"n_out":1,"grid_size":5,
        "grid_range":[-2,2],"k":3}),
    )
    .unwrap();
    assert_eq!(v["grid"], json!([-2.0, -1.0, 0.0, 1.0, 2.0]));
    assert_eq!(v["k"], json!(3));
    let w = &v["spline_weights"];
    assert_eq!(w.as_array().unwrap().len(), 1);
    assert_eq!(w[0].as_array().unwrap().len(), 2);
    assert_eq!(w[0][0].as_array().unwrap().len(), 6);
    assert!(w[0][0]
        .as_array()
        .unwrap()
        .iter()
        .all(|x| x.as_f64() == Some(0.0)));
}
#[test]
fn defect_malformed_rejected_not_panic_or_wrap() {
    // k=0 underflowed k-1; negative k wrapped to huge usize; empty/short grid panicked
    assert!(handle_op("basis", &json!({"x":[0],"grid":[-1,0,1],"k":0})).is_err());
    assert!(handle_op("basis", &json!({"x":[0],"grid":[-1,0,1],"k":-1})).is_err());
    assert!(handle_op("basis", &json!({"x":[0],"grid":[],"k":3})).is_err());
    assert!(handle_op("basis", &json!({"x":[0],"grid":[1],"k":3})).is_err());
    assert!(handle_op("basis", &json!({"x":[0],"grid":[1,0,-1],"k":3})).is_err());
    // layer: ragged x panicked r[p]; weight shape mismatch panicked/truncated
    assert!(handle_op(
        "layer",
        &json!({"x":[[0,0],[0]],"grid":[-1,0,1],"k":3,
        "spline_weights":[[[0,0,0,0],[0,0,0,0]]]})
    )
    .is_err());
    assert!(handle_op(
        "layer",
        &json!({"x":[[0,0]],"grid":[-1,0,1],"k":3,
        "spline_weights":[[[0,0,0,0]]]})
    )
    .is_err());
    assert!(handle_op(
        "layer",
        &json!({"x":[[0]],"grid":[-1,0,1],"k":3,
        "spline_weights":[[[0,0]]]})
    )
    .is_err());
    // forward: empty layers returned input silently
    assert!(handle_op("forward", &json!({"x":[[0]],"layers":[]})).is_err());
    // init: negative dims wrapped to huge alloc; grid_size<2 div-zero; bad range panicked
    assert!(handle_op("init_layer", &json!({"n_in":-1,"n_out":1})).is_err());
    assert!(handle_op("init_layer", &json!({"n_in":1,"n_out":1,"grid_size":1})).is_err());
    assert!(handle_op("init_layer", &json!({"n_in":1,"n_out":1,"grid_range":[1]})).is_err());
    assert!(handle_op(
        "init_layer",
        &json!({"n_in":1,"n_out":1,"grid_range":[2,-2]})
    )
    .is_err());
    assert!(handle_op("init_layer", &json!({"n_in":1,"n_out":1,"k":0})).is_err());
}
