use ref_components::{handle_op, partitions_equal};
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn components_exact() {
    let out = handle_op("components", &json!({"n": 5, "edges": [[0,1],[1,2],[3,4]]})).unwrap();
    assert_eq!(out["sizes"], json!([3, 2]));
    assert_eq!(out["comp"], json!([0, 0, 0, 1, 1]));
    assert_eq!(out["n_singletons"], json!(0));
    let d = &out["size_distribution"];
    assert_eq!(d["n_components"], json!(2));
    assert_eq!(d["n_nodes"], json!(5));
    assert_eq!(d["largest"], json!(3));
    approx(d["mean_size"].as_f64().unwrap(), 2.5);
    approx(d["gini"].as_f64().unwrap(), 0.1);
    approx(d["top1_share"].as_f64().unwrap(), 0.6);
    assert_eq!(d["hist"], json!([[2, 1], [3, 1]]));
    let p = &out["profiles"][0];
    assert_eq!(p["size"], json!(3));
    assert_eq!(p["internal_undirected_pairs"], json!(2));
    assert_eq!(p["cyclomatic_number"], json!(0));
    approx(p["density"].as_f64().unwrap(), 2.0 / 3.0);
    assert_eq!(p["diameter_lower_bound"], json!(2));
    assert_eq!(p["n_leaves_deg1"], json!(2));
    assert_eq!(p["top_hubs"][0]["node_id"], json!("1"));
    assert_eq!(p["top_hubs"][0]["und_degree"], json!(2));
    // Empty graph and singletons.
    let e = handle_op("components", &json!({"n": 0, "edges": []})).unwrap();
    assert_eq!(e["sizes"], json!([]));
    assert_eq!(e["profiles"], json!([]));
    let s = handle_op("components", &json!({"n": 3, "edges": []})).unwrap();
    assert_eq!(s["sizes"], json!([1, 1, 1]));
    assert_eq!(s["n_singletons"], json!(3));
    approx(s["size_distribution"]["gini"].as_f64().unwrap(), 0.0);
}

#[test]
fn triangle_and_bridges_exact() {
    let out = handle_op(
        "components",
        &json!({"n": 3,
        "edges": [[0,1],[1,2],[2,0]], "bridges": [[1,0]]}),
    )
    .unwrap();
    let p = &out["profiles"][0];
    assert_eq!(p["cyclomatic_number"], json!(1));
    approx(p["density"].as_f64().unwrap(), 1.0);
    assert_eq!(p["diameter_lower_bound"], json!(1));
    // Reversed bridge endpoints name the same undirected pair.
    assert_eq!(p["bridges_inside"], json!(1));
    approx(p["bridge_fraction_of_pairs"].as_f64().unwrap(), 1.0 / 3.0);
    assert_eq!(out["bridges_supplied"], json!(1));
}

#[test]
fn partitions_equal_is_partition_equality() {
    assert!(partitions_equal(&[0, 0, 1], &[5, 5, 9]));
    assert!(partitions_equal(&[], &[]));
    assert!(!partitions_equal(&[0, 0, 1], &[0, 1, 1]));
    assert!(!partitions_equal(&[0, 1], &[0, 1, 2]));
    // Same (size, min-node) signature multiset {(2,0),(3,1)}, different
    // partitions: {0,4}|{1,2,3} vs {0,2}|{1,3,4}. Signature equality
    // wrongly called these equal.
    assert!(!partitions_equal(&[0, 1, 1, 1, 0], &[0, 1, 0, 1, 1]));
}

#[test]
fn graph_input_mistypes_rejected_not_wrapped() {
    // Predicate 256 wrapped to 0 ("defines") via `as u8`; mistyped pred
    // silently became 0. Self-loops were silently dropped.
    assert!(handle_op("components", &json!({"n": 2, "edges": [[0, 1, 256]]})).is_err());
    assert!(handle_op("components", &json!({"n": 2, "edges": [[0, 1, "imports"]]})).is_err());
    assert!(handle_op("components", &json!({"n": 2, "edges": [[0, 1, -1]]})).is_err());
    assert!(handle_op("components", &json!({"n": 2, "edges": [[0, 0]]})).is_err());
    assert!(handle_op("components", &json!({"n": 2, "edges": [[0, 2]]})).is_err());
    assert!(handle_op("components", &json!({"n": "2", "edges": []})).is_err());
    // node_types/node_ids/type_names: wrong length or mistyped entries
    // were silently padded/truncated/blanked.
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_types": [0]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_types": [0, 256]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_types": "x"})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_ids": ["a"]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_ids": ["a", 7]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_ids": ["a", "a"]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "type_names": [7]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "type_names": "x"})
    )
    .is_err());
}

#[test]
fn bridges_and_top_k_mistypes_rejected() {
    // Short bridge arrays indexed e[0]/e[1] and panicked; malformed
    // entries were filter_map-dropped; phantom endpoints counted.
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": [[]]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": [[0]]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": ["x"]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": [[0, 5]]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": [[0, 0]]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": "x"})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "top_k": "5"})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "top_k": -1})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "top_k": 1.5})
    )
    .is_err());
}

#[test]
fn typed_profile_exact() {
    let out = handle_op(
        "components",
        &json!({"n": 3,
        "edges": [[0,1,4],[1,2,4]],
        "node_types": [0, 1, 1], "type_names": ["code", "doc"],
        "node_ids": ["a", "b", "c"], "top_k": 1}),
    )
    .unwrap();
    let p = &out["profiles"][0];
    assert_eq!(p["nodes_by_type"], json!([["doc", 2], ["code", 1]]));
    assert_eq!(p["predicates"], json!([["imports", 2]]));
    assert_eq!(p["top_hubs"][0]["node_id"], json!("b"));
    assert_eq!(p["top_hubs"][0]["node_type"], json!("doc"));
    assert_eq!(out["profiles"].as_array().unwrap().len(), 1);
}
