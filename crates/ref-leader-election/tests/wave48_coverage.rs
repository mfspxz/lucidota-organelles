use ref_leader_election::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op("broadcast", &json!({"phase":4,"step":2,"bogus":1})).is_err());
    // Typo'd phases silently defaulted to 8.
    assert!(handle_op("mis", &json!({"graph":{"0":[]},"seed":1,"phasess":0})).is_err());
    assert!(handle_op("broadcast", &json!([4])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found_and_mistyped_phases() {
    assert_eq!(handle_op("miss", &json!({})).unwrap_err().code, "not_found");
    // Mistyped phases silently defaulted to 8.
    assert!(handle_op("mis", &json!({"graph":{"0":[]},"seed":1,"phases":"0"})).is_err());
}
#[test]
fn duplicate_canonical_node_ids_rejected() {
    // "+1" and "01" parse to node 1, silently overwriting adjacency.
    assert!(handle_op("mis", &json!({"graph":{"1":[],"01":[]},"seed":1})).is_err());
    assert!(handle_op("mis", &json!({"graph":{"1":[],"+1":[]},"seed":1})).is_err());
    assert!(handle_op("mis", &json!({"graph":{"-0":[]},"seed":1})).is_err());
}
#[test]
fn invalid_adjacency_rejected() {
    // Asymmetric adjacency: greedy phases=0 elects both endpoints.
    assert!(handle_op(
        "mis",
        &json!({"graph":{"0":[1],"1":[]},"seed":1,"phases":0})
    )
    .is_err());
    // Self-loop node still elected.
    assert!(handle_op("mis", &json!({"graph":{"0":[0]},"seed":1,"phases":0})).is_err());
    // Dangling adjacency reference to a non-node.
    assert!(handle_op("mis", &json!({"graph":{"0":[99]},"seed":1})).is_err());
}
#[test]
fn unbounded_graph_and_work_capped() {
    // Nodes > 100k.
    let mut graph = serde_json::Map::new();
    for i in 0..100_001 {
        graph.insert(i.to_string(), json!([]));
    }
    assert!(handle_op("mis", &json!({"graph":graph,"seed":1,"phases":0})).is_err());
    // Work nodes*phases > 10M (RNG draw per undecided node per phase).
    let mut graph = serde_json::Map::new();
    for i in 0..20_000 {
        graph.insert(i.to_string(), json!([]));
    }
    assert!(handle_op("mis", &json!({"graph":graph,"seed":1,"phases":1024})).is_err());
    // Total adjacency entries > 100k (complete-ish star duplicates are
    // deduped by the set, so use distinct neighbours).
    let mut graph = serde_json::Map::new();
    graph.insert("0".to_string(), json!((1..=100_001).collect::<Vec<i64>>()));
    for i in 1..=100_001 {
        graph.insert(i.to_string(), json!([0]));
    }
    assert!(handle_op("mis", &json!({"graph":graph,"seed":1,"phases":0})).is_err());
}
#[test]
fn valid_semantics_preserved() {
    // Empty graph and absent phases default preserved.
    let out = handle_op("mis", &json!({"graph":{},"seed":7})).unwrap();
    assert_eq!(out["leaders"], json!([]));
    // Duplicate adjacency entries deduped (set semantics preserved).
    let out = handle_op(
        "mis",
        &json!({"graph":{"0":[1,1],"1":[0,0]},"seed":1,"phases":0}),
    )
    .unwrap();
    assert_eq!(out["leaders"], json!([0]));
    let out = handle_op("broadcast", &json!({"phase":4,"step":2})).unwrap();
    assert_eq!(out["p"], json!(0.25));
}
