// Wave6 thin-coverage: ref-bridges had 1 manifest test / 384 src LOC.
use ref_bridges::{build_adj, components_from_adj, handle_op, predicate_name};
use serde_json::json;
use std::collections::HashSet;

fn bridges(n: u64, edges: serde_json::Value) -> serde_json::Value {
    handle_op("bridges", &json!({"n": n, "edges": edges})).unwrap()
}

#[test]
fn path_all_edges_are_bridges() {
    let r = bridges(4, json!([[0, 1], [1, 2], [2, 3]]));
    assert_eq!(r["bridges"], json!([[0, 1], [1, 2], [2, 3]]));
    assert_eq!(r["n_bridges"], 3);
    assert_eq!(r["n_pairs"], 3);
}

#[test]
fn triangle_tail_only_tail_is_bridge() {
    let r = bridges(4, json!([[0, 1], [1, 2], [2, 0], [2, 3]]));
    assert_eq!(r["bridges"], json!([[2, 3]]));
    assert_eq!(r["n_pairs"], 4);
}

#[test]
fn disconnected_and_duplicate_edges_deduped() {
    let r = bridges(4, json!([[0, 1], [2, 3]]));
    assert_eq!(r["n_bridges"], 2);
    let r = bridges(2, json!([[0, 1], [1, 0], [0, 1]]));
    assert_eq!(r["n_pairs"], 1);
    assert_eq!(r["bridges"], json!([[0, 1]]));
    // Self-loops are dropped, not bridges.
    let r = bridges(2, json!([[0, 0], [0, 1]]));
    assert_eq!(r["n_pairs"], 1);
}

#[test]
fn holdout_stratified_deterministic_partition() {
    let edges: Vec<_> = (0..20).map(|i| json!([i, i + 1, 0])).collect();
    let inp = json!({"n": 21, "edges": edges, "seed": 42});
    let r = handle_op("holdout", &inp).unwrap();
    // round(20 * 0.10) = 2 held, 18 train.
    assert_eq!(r["n_held"], 2);
    assert_eq!(r["n_train"], 18);
    assert_eq!(r["frac"], 0.1);
    let r2 = handle_op("holdout", &inp).unwrap();
    assert_eq!(r, r2, "same seed must be deterministic");
    let train: HashSet<String> = r["train"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e.to_string())
        .collect();
    for e in r["held"].as_array().unwrap() {
        assert!(!train.contains(&e.to_string()), "held overlaps train");
    }
}

#[test]
fn adj_and_components_direct() {
    let adj = build_adj(5, &[(0, 1, 0), (1, 2, 0), (3, 4, 0), (1, 0, 0)]);
    assert_eq!(adj[1], vec![0, 2]);
    assert_eq!(adj[0], vec![1]);
    let (comp, sizes) = components_from_adj(&adj);
    assert_eq!(sizes, vec![3, 2]);
    assert_eq!(comp[0], comp[2]);
    assert_ne!(comp[0], comp[3]);
    assert_eq!(comp[3], comp[4]);
}

#[test]
fn predicate_names_and_errors() {
    assert_eq!(predicate_name(0), "defines");
    assert_eq!(predicate_name(4), "imports");
    assert_eq!(predicate_name(99), "?");
    assert!(handle_op("bridges", &json!({"n": 2, "edges": [[0, 9]]})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
