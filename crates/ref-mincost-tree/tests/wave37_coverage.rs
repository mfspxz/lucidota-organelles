use ref_mincost_tree::handle_op;
use serde_json::json;

#[test]
fn unknown_fields_rejected() {
    // Typo'd path_weight must not silently default to 0.2.
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes": {"r": [0, 0]}, "edges": [], "root": "r", "path_weigh": 5})
    )
    .is_err());
    assert!(handle_op(
        "length",
        &json!({"a": [0, 0], "b": [3, 4], "path_weight": 1})
    )
    .is_err());
    assert!(handle_op("length", &json!([[0, 0], [3, 4]])).is_err());
}

#[test]
fn caps_enforced() {
    let mut nodes = serde_json::Map::new();
    for i in 0..100_001 {
        nodes.insert(format!("n{i}"), json!([i, 0]));
    }
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes": nodes, "edges": [], "root": "n0"})
    )
    .is_err());
}

#[test]
fn whitespace_node_name_rejected() {
    assert!(handle_op(
        "tree_cost",
        &json!({"nodes": {"  ": [0, 0]}, "edges": [], "root": "  "})
    )
    .is_err());
}

#[test]
fn defaults_preserved() {
    // Absent path_weight defaults to 0.2: material 5, path_sum 5,
    // cost 5 + 0.2*5 = 6.
    let out = handle_op(
        "tree_cost",
        &json!({"nodes": {"r": [0, 0], "a": [3, 4]},
                "edges": [["r", "a"]], "root": "r"}),
    )
    .unwrap();
    assert_eq!(out["cost"], json!(6.0));
    assert_eq!(out["material"], json!(5.0));
    assert_eq!(out["path_sum"], json!(5.0));
}

#[test]
fn chain_exact_and_order_independent() {
    // Edge order reversed: same material/path_sum/cost.
    let out = handle_op(
        "tree_cost",
        &json!({"nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 4]},
                "edges": [["a", "b"], ["r", "a"]], "root": "r"}),
    )
    .unwrap();
    assert_eq!(out["material"], json!(8.0));
    assert_eq!(out["path_sum"], json!(13.0));
    assert_eq!(out["distances"]["b"], json!(8.0));
}

#[test]
fn unknown_op_not_found() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}
