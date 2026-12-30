use ref_mistletoe::{handle_op, manifest};
use serde_json::json;
fn star() -> serde_json::Value {
    json!({"nodes":["a","b","c"],"adj":{"a":["c"],"b":["c"],"c":["a","b"]}})
}
#[test]
fn valid_semantics_preserved78() {
    // Absent damping/iterations/tolerance/source/edge_count/generated_at.
    let v = handle_op("scores", &star()).unwrap();
    assert_eq!(v["source"], json!("supplied"));
    assert_eq!(v["generated_at"], json!(null));
    assert_eq!(v["edge_count"], json!(2));
    assert!((v["pagerank"]["c"].as_f64().unwrap() - 0.4864866987604733).abs() < 1e-9);
    let v = handle_op("degree", &star()).unwrap();
    assert_eq!(v["degree_centrality"], json!({"a":1,"b":1,"c":2}));
}
#[test]
fn manifest_schemas_closed78() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        (
            "pagerank",
            vec!["nodes", "adj", "damping", "iterations", "tolerance"],
        ),
        ("degree", vec!["nodes", "adj"]),
        ("components", vec!["nodes", "adj"]),
        (
            "scores",
            vec![
                "nodes",
                "adj",
                "damping",
                "iterations",
                "tolerance",
                "generated_at",
                "source",
                "edge_count",
            ],
        ),
        ("load", vec![]),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn identity_and_echo78() {
    // Node/source/generated_at identities up to 1M chars with controls.
    assert!(handle_op("degree", &json!({"nodes": ["x".repeat(4097)], "adj": {}})).is_err());
    assert!(handle_op("degree", &json!({"nodes": ["a\u{1}b"], "adj": {}})).is_err());
    let mut g = star();
    g["source"] = json!("x".repeat(4097));
    assert!(handle_op("scores", &g).is_err());
    let mut g = star();
    g["generated_at"] = json!("2026\u{1}12");
    assert!(handle_op("scores", &g).is_err());
    // No total identity budget: 300 nodes x 4000 chars = 1.2M chars.
    let nodes: Vec<String> = (0..300)
        .map(|i| format!("{:04}{}", i, "x".repeat(3996)))
        .collect();
    assert!(handle_op("degree", &json!({"nodes": nodes, "adj": {}})).is_err());
    let mut i = star();
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("degree", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn optional_first78() {
    // Mistyped optionals/passthrough masked by malformed graph.
    let e = handle_op(
        "pagerank",
        &json!({"nodes": "x", "adj": {}, "damping": "x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("damping"), "{}", e.message);
    let e = handle_op(
        "pagerank",
        &json!({"nodes": "x", "adj": {}, "iterations": "x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("iterations"), "{}", e.message);
    let mut g = json!({"nodes": "x", "adj": {}});
    g["source"] = json!(42);
    let e = handle_op("scores", &g).unwrap_err();
    assert!(e.message.contains("source"), "{}", e.message);
    let mut g = json!({"nodes": "x", "adj": {}});
    g["edge_count"] = json!("3");
    let e = handle_op("scores", &g).unwrap_err();
    assert!(e.message.contains("edge_count"), "{}", e.message);
}
#[test]
fn shape_cap_before_clone78() {
    // Nodes cap masked by a mistyped first entry (clone/convert first).
    let mut nodes: Vec<serde_json::Value> = vec![json!(42)];
    nodes.extend((0..100_000).map(|i| json!(format!("n{i}"))));
    let e = handle_op("degree", &json!({"nodes": nodes, "adj": {}})).unwrap_err();
    assert!(e.message.contains("nodes exceeds"), "{}", e.message);
    // Adjacency total cap masked by a mistyped entry in an earlier key.
    let adj = json!({"a": [42], "b": vec!["a"; 100_001]});
    let e = handle_op("degree", &json!({"nodes": ["a", "b"], "adj": adj})).unwrap_err();
    assert!(e.message.contains("adj exceeds"), "{}", e.message);
}
#[test]
fn guard_property78() {
    // PageRank sums to 1; components partition the node set.
    let v = handle_op("pagerank", &star()).unwrap();
    let sum: f64 = v["pagerank"]
        .as_object()
        .unwrap()
        .values()
        .map(|x| x.as_f64().unwrap())
        .sum();
    assert!((sum - 1.0).abs() < 1e-9, "{sum}");
    let v = handle_op(
        "components",
        &json!({"nodes":["a","b","c","d"],"adj":{"a":["b"],"b":["a"],"c":[],"d":[]}}),
    )
    .unwrap();
    let total: usize = v["connected_components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_array().unwrap().len())
        .sum();
    assert_eq!(total, 4);
}
