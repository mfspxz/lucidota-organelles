use ref_label_propagation::handle_op;
use serde_json::json;

#[test]
fn unknown_fields_and_op_rejected() {
    // Typo'd max_iter silently fell back to 100; typo'd weight to 1.0.
    assert!(handle_op(
        "communities",
        &json!({"edges": [{"a": "a", "b": "b"}], "max_iterr": 1})
    )
    .is_err());
    assert!(handle_op(
        "communities",
        &json!({"edges": [{"a": "a", "b": "b", "weigth": 5.0}]})
    )
    .is_err());
    assert!(handle_op(
        "score",
        &json!({"edges": [{"a": "a", "b": "b"}],
        "communities": [["a", "b"]], "max_iter": 5})
    )
    .is_err());
    assert!(handle_op("communities", &json!([])).is_err());
    assert!(handle_op("score", &json!("x")).is_err());
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn padded_and_duplicate_identities_rejected() {
    assert!(handle_op("communities", &json!({"edges": [{"a": " a", "b": "b"}]})).is_err());
    assert!(handle_op("communities", &json!({"edges": [{"a": "a", "b": "b "}]})).is_err());
    assert!(handle_op("communities", &json!({"edges": [{"a": " ", "b": "b"}]})).is_err());
    assert!(handle_op(
        "communities",
        &json!({"nodes": ["a", "a"],
        "edges": [{"a": "a", "b": "b"}]})
    )
    .is_err());
    assert!(handle_op(
        "communities",
        &json!({"nodes": [" a"],
        "edges": [{"a": "a", "b": "b"}]})
    )
    .is_err());
    assert!(handle_op(
        "score",
        &json!({"edges": [{"a": "a", "b": "b"}],
        "communities": [[" a", "b"]]})
    )
    .is_err());
}

#[test]
fn caps_and_work_cap() {
    let edges: Vec<_> = (0..100_001)
        .map(|i| json!({"a": format!("n{i}"), "b": format!("n{}", i + 1)}))
        .collect();
    assert!(handle_op("communities", &json!({"edges": edges})).is_err());
    // max_iter 10000 over a 2000-node graph is unbounded synchronous work
    // (per-round label clones + visited-state set).
    let edges: Vec<_> = (0..1999)
        .map(|i| json!({"a": format!("n{i}"), "b": format!("n{}", i + 1)}))
        .collect();
    assert!(handle_op("communities", &json!({"edges": edges, "max_iter": 10000})).is_err());
    // Same graph with the default iteration budget still runs.
    let edges: Vec<_> = (0..1999)
        .map(|i| json!({"a": format!("n{i}"), "b": format!("n{}", i + 1)}))
        .collect();
    assert!(handle_op("communities", &json!({"edges": edges})).is_ok());
}

#[test]
fn weight_overflow_rejected() {
    // Parallel weights summed to inf; modularity became NaN (JSON null).
    let bad = json!({"edges": [
        {"a": "a", "b": "b", "weight": 1e308},
        {"a": "b", "b": "a", "weight": 1e308}],
        "communities": [["a", "b"]]});
    assert!(handle_op("score", &bad).is_err());
    let bad = json!({"edges": [
        {"a": "a", "b": "b", "weight": 1e308},
        {"a": "a", "b": "b", "weight": 1e308}]});
    assert!(handle_op("communities", &bad).is_err());
    // Distinct huge edges: total weight overflow in score.
    let bad = json!({"edges": [
        {"a": "a", "b": "b", "weight": 1e308},
        {"a": "b", "b": "c", "weight": 1e308}],
        "communities": [["a", "b", "c"]]});
    assert!(handle_op("score", &bad).is_err());
}

#[test]
fn score_partition_and_caps() {
    let many: Vec<_> = (0..100_001).map(|i| json!([format!("n{i}")])).collect();
    assert!(handle_op(
        "score",
        &json!({"edges": [{"a": "a", "b": "b"}],
        "communities": many})
    )
    .is_err());
    assert!(handle_op(
        "score",
        &json!({"edges": [{"a": "a", "b": "b"}],
        "communities": [["a"]]})
    )
    .is_err());
    assert!(handle_op(
        "score",
        &json!({"edges": [{"a": "a", "b": "b"}],
        "communities": [["a", "b"], ["a"]]})
    )
    .is_err());
}

#[test]
fn valid_semantics_preserved() {
    // Parallel edges sum weights; isolated explicit node keeps own label;
    // weight defaults to 1; oscillation reported, not hidden.
    let out = handle_op(
        "score",
        &json!({"edges": [
        {"a": "a", "b": "b"}, {"a": "b", "b": "a", "weight": 2.0}],
        "communities": [["a", "b"]]}),
    )
    .unwrap();
    assert_eq!(out["total_weight"], json!(3.0));
    assert_eq!(out["intra_fraction"], json!(1.0));
    let out = handle_op(
        "communities",
        &json!({"nodes": ["iso"],
        "edges": [{"a": "a", "b": "b"}, {"a": "b", "b": "c"}, {"a": "a", "b": "c"}]}),
    )
    .unwrap();
    assert_eq!(out["community_count"], json!(2));
    let out = handle_op("communities", &json!({"edges": [{"a": "a", "b": "b"}]})).unwrap();
    assert_eq!(out["oscillated"], json!(true));
}
