use ref_mistletoe::handle_op;
use serde_json::json;
fn star() -> serde_json::Value {
    json!({"nodes":["a","b","c"],"adj":{"a":["c"],"b":["c"],"c":["a","b"]}})
}
#[test]
fn unknown_fields_and_typos_rejected() {
    let mut g = star();
    g["bogus"] = json!(1);
    assert!(handle_op("pagerank", &g).is_err(), "unknown field");
    let mut g = star();
    g["dampin"] = json!(0.5);
    assert!(
        handle_op("pagerank", &g).is_err(),
        "typo damping silently defaulted"
    );
    let mut g = star();
    g["source"] = json!("x");
    assert!(
        handle_op("degree", &g).is_err(),
        "scores-only field on degree"
    );
    assert!(handle_op("pagerank", &json!([1, 2])).is_err(), "non-object");
    assert!(handle_op("load", &json!({"bogus": 1})).is_err());
}
#[test]
fn unknown_op_not_found_load_rejected() {
    let e = handle_op("pagerankk", &star()).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("load", &json!({})).unwrap_err();
    assert_eq!(e.code, "rejected", "known op load stays rejected");
}
#[test]
fn padded_blank_duplicate_identities_rejected() {
    assert!(
        handle_op("degree", &json!({"nodes":[" a"],"adj":{" a":[]}})).is_err(),
        "padded node"
    );
    assert!(
        handle_op("degree", &json!({"nodes":[""],"adj":{"":[]}})).is_err(),
        "blank node"
    );
    assert!(
        handle_op(
            "degree",
            &json!({"nodes":["a","b"],"adj":{"a":["b","b"],"b":[]}})
        )
        .is_err(),
        "duplicate neighbour inflates degree"
    );
    assert!(
        handle_op(
            "degree",
            &json!({"nodes":["a","b"],"adj":{"a":[" b"],"b":[]}})
        )
        .is_err(),
        "padded neighbour"
    );
}
#[test]
fn unbounded_inputs_capped() {
    let nodes: Vec<String> = (0..100_001).map(|i| format!("n{i}")).collect();
    assert!(
        handle_op("degree", &json!({"nodes": nodes, "adj": {}})).is_err(),
        "nodes cap"
    );
    let long = "x".repeat(1_000_001);
    assert!(
        handle_op("degree", &json!({"nodes": [long], "adj": {}})).is_err(),
        "id length cap"
    );
}
#[test]
fn scores_mistyped_passthrough_rejected_valid_preserved() {
    let mut g = star();
    g["source"] = json!(42);
    assert!(
        handle_op("scores", &g).is_err(),
        "source mistyped silently defaulted"
    );
    let mut g = star();
    g["edge_count"] = json!("3");
    assert!(
        handle_op("scores", &g).is_err(),
        "edge_count mistyped silently recomputed"
    );
    let mut g = star();
    g["edge_count"] = json!(-1);
    assert!(handle_op("scores", &g).is_err(), "negative edge_count");
    let mut g = star();
    g["generated_at"] = json!(42);
    assert!(
        handle_op("scores", &g).is_err(),
        "generated_at mistyped echoed"
    );
    let mut g = star();
    g["generated_at"] = json!("  ");
    assert!(
        handle_op("scores", &g).is_err(),
        "blank generated_at echoed"
    );
    let mut g = star();
    g["generated_at"] = json!("2026-12-29T00:00:00Z");
    g["source"] = json!("supplied-x");
    g["edge_count"] = json!(7);
    let v = handle_op("scores", &g).unwrap();
    assert_eq!(v["generated_at"], json!("2026-12-29T00:00:00Z"));
    assert_eq!(v["source"], json!("supplied-x"));
    assert_eq!(v["edge_count"], json!(7), "passthrough preserved");
    let v = handle_op("scores", &star()).unwrap();
    assert_eq!(
        v["generated_at"],
        json!(null),
        "absent generated_at preserved"
    );
    assert_eq!(v["source"], json!("supplied"));
}
#[test]
fn pagerank_work_capped() {
    let n = 600usize;
    let nodes: Vec<String> = (0..n).map(|i| format!("n{i}")).collect();
    let mut adj = serde_json::Map::new();
    for i in 0..n {
        adj.insert(format!("n{i}"), json!([format!("n{}", (i + 1) % n)]));
    }
    let g = json!({"nodes": nodes, "adj": adj, "iterations": 10000, "tolerance": 0});
    assert!(
        handle_op("pagerank", &g).is_err(),
        "iterations*(nodes+edges) work cap"
    );
    // Valid small pagerank still exact-ish and defaults preserved.
    let v = handle_op("pagerank", &star()).unwrap();
    assert!((v["pagerank"]["c"].as_f64().unwrap() - 0.4864866987604733).abs() < 1e-9);
}
