use ref_components::handle_op;
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    // Duplicate/reversed edges dedup (pre-existing semantics).
    let out = handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1],[1,0],[0,1]], "top_k": 0}),
    )
    .unwrap();
    assert_eq!(out["sizes"], json!([2]));
    assert_eq!(out["profiles"], json!([]));
    let out = handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": [[1,0]]}),
    )
    .unwrap();
    assert_eq!(out["bridges_supplied"], json!(1));
}

#[test]
fn unknown_fields_and_non_object_rejected() {
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "directed": true})
    )
    .is_err());
    assert!(handle_op("components", &json!({"n": 2, "edges": [], "topk": 3})).is_err());
    for bad in [json!("x"), json!([1]), json!(null)] {
        assert!(handle_op("components", &bad).is_err(), "{bad}");
    }
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}

#[test]
fn bridge_identity_defects_rejected() {
    // Duplicate bridges (incl. reversed) were silently deduped.
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": [[0,1],[1,0]]})
    )
    .is_err());
    // A bridge that is not an edge in the graph was silently accepted.
    assert!(handle_op(
        "components",
        &json!({"n": 3, "edges": [[0,1]], "bridges": [[1,2]]})
    )
    .is_err());
    // top_k above cap (profile BFS is O(top_k * n)).
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "top_k": 1001})
    )
    .is_err());
    // Work cap: many components x large n.
    let n = 20_000u64;
    let edges: Vec<_> = (0..n).step_by(2).map(|i| json!([i, i + 1])).collect();
    assert!(handle_op(
        "components",
        &json!({"n": n, "edges": edges, "top_k": 1000})
    )
    .is_err());
}

#[test]
fn padded_and_duplicate_identities_rejected() {
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_ids": [" a", "a"]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_ids": ["a ", "b"]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "type_names": ["code", "code"]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "type_names": [" code"]})
    )
    .is_err());
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "type_names": []})
    )
    .is_err());
    // type_id beyond supplied type_names silently became "?".
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [], "node_types": [0, 5], "type_names": ["code", "doc"]})
    )
    .is_err());
}

#[test]
fn edges_count_capped() {
    let edges: Vec<_> = (0..1_000_001).map(|_| json!([0, 1])).collect();
    assert!(handle_op("components", &json!({"n": 2, "edges": edges})).is_err());
}

#[test]
fn identity_lengths_and_counts_capped() {
    let big = "a".repeat(4097);
    assert!(handle_op(
        "components",
        &json!({"n": 1, "edges": [], "node_ids": [big]})
    )
    .is_err());
    let names: Vec<_> = (0..257).map(|i| json!(format!("t{i}"))).collect();
    assert!(handle_op(
        "components",
        &json!({"n": 1, "edges": [], "type_names": names})
    )
    .is_err());
    let bridges: Vec<_> = (0..100_001).map(|_| json!([0, 1])).collect();
    assert!(handle_op(
        "components",
        &json!({"n": 2, "edges": [[0,1]], "bridges": bridges})
    )
    .is_err());
}
