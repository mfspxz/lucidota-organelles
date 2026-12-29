// Wave5 thin-coverage: ref-leiden had 1 manifest test / 600 src LOC.
use ref_leiden::handle_op;
use serde_json::json;
fn two_triangles() -> serde_json::Value {
    json!({"n":6,"edges":[[0,1],[1,2],[0,2],[3,4],[4,5],[3,5],[2,3]],"seed":42})
}
#[test]
fn two_triangles_split_3_3() {
    let r = handle_op("leiden", &two_triangles()).unwrap();
    assert_eq!(r["sizes"], json!([3, 3]));
    let m = r["membership"].as_array().unwrap();
    assert_eq!(m[0], m[1]);
    assert_eq!(m[3], m[4]);
    assert_ne!(m[0], m[3]);
    assert!((r["modularity"].as_f64().unwrap() - 0.35714285714285715).abs() < 1e-9);
}
#[test]
fn deterministic_same_seed() {
    assert_eq!(
        handle_op("leiden", &two_triangles()).unwrap(),
        handle_op("leiden", &two_triangles()).unwrap()
    );
}
#[test]
fn no_edges_sizes_sum_to_n() {
    let r = handle_op("leiden", &json!({"n":3,"edges":[],"seed":1})).unwrap();
    let sum: u64 = r["sizes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_u64().unwrap())
        .sum();
    assert_eq!(sum, 3);
    assert_eq!(r["membership"].as_array().unwrap().len(), 3);
}
#[test]
fn single_clique_one_community() {
    let r = handle_op(
        "leiden",
        &json!({"n":4,"edges":[[0,1],[0,2],[0,3],[1,2],[1,3],[2,3]],"seed":3}),
    )
    .unwrap();
    assert_eq!(r["sizes"], json!([4]));
}
#[test]
fn unknown_op_err() {
    assert!(handle_op("nope", &two_triangles()).is_err());
}
