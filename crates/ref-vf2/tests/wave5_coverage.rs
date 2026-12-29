// Wave5 thin-coverage: ref-vf2 had 1 manifest test / 449 src LOC.
use ref_vf2::handle_op;
use serde_json::json;
fn tri(monotone: bool) -> serde_json::Value {
    json!({"n":4,"edges":[[0,1],[0,2],[0,3],[1,2],[1,3],[2,3]],
 "pattern":{"nodes":[{},{},{}],"edges":[[0,1],[1,2],[0,2]],"monotone":monotone}})
}
#[test]
fn triangle_in_k4_monotone_four() {
    let r = handle_op("match", &tri(true)).unwrap();
    assert_eq!(r["count"], 4);
    assert_eq!(r["truncated"], false);
}
#[test]
fn triangle_in_k4_injective_24() {
    let r = handle_op("match", &tri(false)).unwrap();
    assert_eq!(r["count"], 24);
}
#[test]
fn cap_truncates() {
    let mut inp = tri(false);
    inp["cap"] = json!(5);
    inp["sample_cap"] = json!(2);
    let r = handle_op("match", &inp).unwrap();
    assert_eq!(r["count"], 5);
    assert_eq!(r["truncated"], true);
    assert_eq!(r["samples"].as_array().unwrap().len(), 2);
}
#[test]
fn non_edge_excludes_triangle() {
    let inp = json!({"n":3,"edges":[[0,1],[1,2],[0,2]],
  "pattern":{"nodes":[{},{},{}],"edges":[[0,1],[1,2]],"non_edges":[[0,2]],"monotone":true}});
    let r = handle_op("match", &inp).unwrap();
    assert_eq!(r["count"], 0);
}
#[test]
fn type_constraint_filters() {
    let inp = json!({"n":3,"edges":[[0,1],[1,2]],"node_types":[1,0,1],
  "pattern":{"nodes":[{"types":[1]},{"types":[0]},{"types":[1]}],"edges":[[0,1],[1,2]],"monotone":true}});
    let r = handle_op("match", &inp).unwrap();
    assert_eq!(r["count"], 1);
}
#[test]
fn empty_pattern_and_unknown_op_err() {
    assert!(handle_op("match", &json!({"n":1,"edges":[],"pattern":{"nodes":[]}})).is_err());
    assert!(handle_op("nope", &json!({"n":1,"edges":[]})).is_err());
}
