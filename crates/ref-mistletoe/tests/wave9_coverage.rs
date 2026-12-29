use ref_mistletoe::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-9, "{a} != {b}");
}
fn star() -> serde_json::Value {
    json!({"nodes":["a","b","c"],"adj":{"a":["c"],"b":["c"],"c":["a","b"]}})
}
#[test]
fn pagerank_star_exact() {
    let v = handle_op("pagerank", &star()).unwrap();
    close(v["pagerank"]["a"].as_f64().unwrap(), 0.25675665061976327);
    close(v["pagerank"]["b"].as_f64().unwrap(), 0.25675665061976327);
    close(v["pagerank"]["c"].as_f64().unwrap(), 0.4864866987604733);
}
#[test]
fn pagerank_complete_and_dangling_exact() {
    let v = handle_op(
        "pagerank",
        &json!({"nodes":["a","b"],"adj":{"a":["b"],"b":["a"]}}),
    )
    .unwrap();
    close(v["pagerank"]["a"].as_f64().unwrap(), 0.5);
    close(v["pagerank"]["b"].as_f64().unwrap(), 0.5);
    let v = handle_op("pagerank", &json!({"nodes":[],"adj":{}})).unwrap();
    assert_eq!(v["pagerank"], json!({}));
}
#[test]
fn degree_exact() {
    let v = handle_op("degree", &star()).unwrap();
    assert_eq!(v["degree_centrality"], json!({"a":1,"b":1,"c":2}));
}
#[test]
fn components_and_scores_exact() {
    let g = json!({"nodes":["a","b","c","d"],"adj":{"a":["b"],"b":["a"],"c":[],"d":[]}});
    let v = handle_op("components", &g).unwrap();
    assert_eq!(v["connected_components"], json!([["a", "b"], ["c"], ["d"]]));
    let v = handle_op("scores", &g).unwrap();
    assert_eq!(v["node_count"], json!(4));
    assert_eq!(v["edge_count"], json!(1));
    assert_eq!(v["component_count"], json!(3));
    assert_eq!(v["top10_degree"][0], json!({"node":"a","degree":1}));
    assert_eq!(v["source"], json!("supplied"));
}
#[test]
fn defect_unknown_neighbour_or_key_rejected_not_panic() {
    // neighbour "x" not in nodes but present as adj key: rank["x"] panicked
    assert!(handle_op(
        "pagerank",
        &json!({"nodes":["a"],"adj":{"a":["x"],"x":["a"]}})
    )
    .is_err());
    assert!(handle_op("degree", &json!({"nodes":["a"],"adj":{"z":["a"]}})).is_err());
}
#[test]
fn defect_bad_params_rejected() {
    let mut g = star();
    g["damping"] = json!(1.5);
    assert!(handle_op("pagerank", &g).is_err());
    let mut g = star();
    g["iterations"] = json!(-1);
    assert!(handle_op("pagerank", &g).is_err());
    let mut g = star();
    g["iterations"] = json!(100000000);
    assert!(handle_op("pagerank", &g).is_err());
    let mut g = star();
    g["tolerance"] = json!(-1.0);
    assert!(handle_op("pagerank", &g).is_err());
    assert!(handle_op("pagerank", &json!({"nodes":["a","a"],"adj":{"a":[]}})).is_err());
    assert!(handle_op("pagerank", &json!({"nodes":["a"],"adj":[]})).is_err());
}
