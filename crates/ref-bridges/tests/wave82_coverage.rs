use ref_bridges::{
    build_adj, components_from_adj, find_bridges_from_pairs, handle_op, manifest, Graph,
};
use serde_json::json;
#[test]
fn valid_semantics_preserved82() {
    let v = handle_op("bridges", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(v["bridges"], json!([[0, 1], [1, 2]]));
    let v = handle_op("holdout", &json!({"n":2,"edges":[[0,1]],"seed":0})).unwrap();
    assert_eq!(
        v["n_train"].as_u64().unwrap() + v["n_held"].as_u64().unwrap(),
        1
    );
}
#[test]
fn manifest_schemas_closed_and_echo_bounded82() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
        for k in ["n", "edges", "node_types", "node_ids", "type_names"] {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
    let hold = m["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["op"] == "holdout")
        .unwrap();
    assert!(hold["input_schema"]["properties"].get("seed").is_some());
    let br = m["contracts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["op"] == "bridges")
        .unwrap();
    assert!(br["input_schema"]["properties"].get("seed").is_none());
    let mut i = json!({"n":2,"edges":[[0,1]]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("bridges", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn identity_bounds_and_total_budget82() {
    assert!(handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,1]],
        "node_ids":["a".repeat(5000),"b"]})
    )
    .is_err());
    assert!(handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,1]],
        "node_ids":["a\u{1}b","b"]})
    )
    .is_err());
    assert!(handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,1]],
        "type_names":["t".repeat(5000)]})
    )
    .is_err());
    // Total identity chars across node_ids was unbudgeted (cloned twice).
    let ids: Vec<String> = (0..300)
        .map(|i| format!("n{i:03}{}", "x".repeat(3996)))
        .collect();
    assert!(handle_op("bridges", &json!({"n":300,"edges":[],"node_ids":ids})).is_err());
}
#[test]
fn validation_order_seed_and_metadata_first82() {
    let e = handle_op("holdout", &json!({"n":2,"edges":[[0,9]],"seed":"x"})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
    let e = handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,9]],"node_ids":["a","a"]}),
    )
    .unwrap_err();
    assert!(e.message.contains("node_ids"), "{}", e.message);
    let e = handle_op("bridges", &json!({"n":2,"edges":[[0,9]],"type_names":[""]})).unwrap_err();
    assert!(e.message.contains("type_names"), "{}", e.message);
}
#[test]
fn direct_api_out_of_range_no_panic82() {
    // Direct-API out-of-range pairs/neighbours panicked on indexing.
    assert_eq!(
        find_bridges_from_pairs(2, &[(0, 5, 0), (0, 1, 0)]),
        vec![(0, 1)]
    );
    assert_eq!(
        build_adj(2, &[(0, 9, 0), (0, 1, 0)]),
        vec![vec![1], vec![0]]
    );
    let (_comp, sizes) = components_from_adj(&[vec![9], vec![]]);
    assert_eq!(sizes, vec![1, 1]);
    let g = Graph {
        nodes: vec![],
        type_names: vec![],
        edges: vec![],
        und_simple: vec![],
        und_typed: vec![],
    };
    assert_eq!(g.und_degree(99), 0);
    assert_eq!(g.type_name(99), "?");
}
#[test]
fn pinned_semantics_guard82() {
    // Pinned: self-loops dropped, duplicate edges deduped, pred 255 ok, n=0.
    let v = handle_op(
        "bridges",
        &json!({"n":2,"edges":[[0,0],[0,1],[1,0],[0,1,255]]}),
    )
    .unwrap();
    assert_eq!(v["n_pairs"], json!(1));
    assert_eq!(v["bridges"], json!([[0, 1]]));
    let v = handle_op("bridges", &json!({"n":0,"edges":[]})).unwrap();
    assert_eq!(v["n_bridges"], json!(0));
}
