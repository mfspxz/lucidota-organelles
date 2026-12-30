use ref_union_find::{cluster_pairs, handle_op};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let out = handle_op(
        "cluster",
        &json!({"n":4,"pairs":[[0,1,2.0],[2,3,1.0]],"threshold":2}),
    )
    .unwrap();
    assert_eq!(out["clusters"], json!([[0, 1], [2], [3]]));
    assert_eq!(out["pairs_used"], json!(1));
    let out = handle_op("components", &json!({"n":4,"edges":[[2,3]]})).unwrap();
    assert_eq!(out["comp"], json!([1, 2, 0, 0]));
    assert_eq!(
        handle_op("components", &json!({"n":0,"edges":[]})).unwrap()["sizes"],
        json!([])
    );
    // direct self-pair semantics preserved
    assert_eq!(cluster_pairs(2, &[(0, 0, 5.0)], 2.0).1, 1);
}
#[test]
fn unknown_and_cross_fields_rejected() {
    for (op, bad) in [
        (
            "cluster",
            json!({"n":2,"pairs":[],"threshold":1,"edges":[]}),
        ),
        (
            "cluster",
            json!({"n":2,"pairs":[],"threshold":1,"threshhold":1}),
        ),
        ("components", json!({"n":2,"edges":[],"threshold":1})),
        ("components", json!({"n":2,"edges":[],"pairs":[]})),
        ("components", json!({"n":2,"edges":[],"directed":true})),
    ] {
        assert!(handle_op(op, &bad).is_err(), "{op} {bad}");
    }
}
#[test]
fn duplicate_pair_rejected() {
    // pairs_used double-counts the same unordered pair
    assert!(handle_op(
        "cluster",
        &json!({"n":2,"pairs":[[0,1,5.0],[0,1,5.0]],"threshold":2})
    )
    .is_err());
    assert!(handle_op(
        "cluster",
        &json!({"n":3,"pairs":[[0,1,5.0],[1,2,5.0],[0,1,1.0]],"threshold":2})
    )
    .is_err());
}
#[test]
fn reversed_duplicate_pair_rejected() {
    assert!(handle_op(
        "cluster",
        &json!({"n":2,"pairs":[[0,1,5.0],[1,0,5.0]],"threshold":2})
    )
    .is_err());
}
#[test]
fn duplicate_and_reversed_component_edge_rejected() {
    assert!(handle_op("components", &json!({"n":2,"edges":[[0,1],[0,1]]})).is_err());
    assert!(handle_op("components", &json!({"n":2,"edges":[[0,1],[1,0]]})).is_err());
}
#[test]
fn self_pair_and_self_edge_rejected_via_handle() {
    assert!(handle_op("cluster", &json!({"n":2,"pairs":[[0,0,5.0]],"threshold":2})).is_err());
    assert!(handle_op("components", &json!({"n":2,"edges":[[0,0],[0,1]]})).is_err());
}
