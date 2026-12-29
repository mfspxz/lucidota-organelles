// Wave5 thin-coverage: ref-motifs had 1 manifest test / 842 src LOC.
use ref_motifs::{handle_op, hex_encode, predicate_name};
use serde_json::json;
fn g(n: u64, edges: serde_json::Value) -> serde_json::Value {
    json!({"n":n,"edges":edges})
}
#[test]
fn triangle_k4_is_four() {
    let r = handle_op(
        "triangle",
        &g(4, json!([[0, 1], [0, 2], [0, 3], [1, 2], [1, 3], [2, 3]])),
    )
    .unwrap();
    assert_eq!(r["count"], 4);
    assert_eq!(r["vf2_truncated"], false);
}
#[test]
fn triangle_path_is_zero() {
    let r = handle_op("triangle", &g(3, json!([[0, 1], [1, 2]]))).unwrap();
    assert_eq!(r["count"], 0);
}
#[test]
fn star3_centre_degree4() {
    let r = handle_op("star3", &g(5, json!([[0, 1], [0, 2], [0, 3], [0, 4]]))).unwrap();
    assert_eq!(r["count"], 4);
    assert_eq!(r["count_method"], "combinatorial");
}
#[test]
fn broker_stats_star_centre() {
    let mut inp = g(5, json!([[0, 1], [0, 2], [0, 3], [0, 4]]));
    inp["top_n"] = json!(1);
    let r = handle_op("broker_stats", &inp).unwrap();
    let b = &r["brokers"][0];
    assert_eq!(b["degree"], 4);
    assert_eq!(b["leaf_pairs"], 6);
    assert_eq!(b["connected_leaf_pairs"], 0);
    assert_eq!(b["broker_fraction"], 1.0);
}
#[test]
fn names_and_hex() {
    assert_eq!(predicate_name(4), "imports");
    assert_eq!(hex_encode(&[0xde, 0xad]), "dead");
    assert_eq!(hex_encode(&[]), "");
}
#[test]
fn unknown_op_and_bad_edge_err() {
    assert!(handle_op("nope", &g(2, json!([[0, 1]]))).is_err());
    assert!(handle_op("triangle", &g(2, json!([[0, 9]]))).is_err());
}
