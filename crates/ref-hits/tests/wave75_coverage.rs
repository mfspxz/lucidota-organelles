use ref_hits::{handle_op, manifest, step, Graph};
use serde_json::json;
#[test]
fn valid_semantics_preserved75() {
    let o = handle_op(
        "rank",
        &json!({"edges":[["a","b"],["a","b"],["b","a"]],"nodes":["a","b","iso"]}),
    )
    .unwrap();
    assert_eq!(o["converged"], json!(true));
    assert_eq!(o["duplicate_edges_dropped"], json!(1));
    assert_eq!(o["node_count"], json!(3));
    assert_eq!(o["tol"], json!(1e-12));
    // absent hub entries default 0
    let o = handle_op(
        "step",
        &json!({"edges":[["a","d"],["b","d"]],"hub":{"a":1.0}}),
    )
    .unwrap();
    assert!((o["authority"]["d"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert!((o["hub"]["b"].as_f64().unwrap() - 1.0 / 2f64.sqrt()).abs() < 1e-12);
    assert!((o["authority"]["b"].as_f64().unwrap()).abs() < 1e-12);
}
#[test]
fn manifest_schemas_closed75() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("rank", vec!["edges", "nodes", "tol", "max_iter"]),
        ("step", vec!["edges", "nodes", "hub"]),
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
fn identity_and_echo_bounds75() {
    assert!(handle_op("rank", &json!({"edges":[["x".repeat(4097),"b"]]})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a\nb","c"]]})).is_err());
    assert!(handle_op(
        "rank",
        &json!({"edges":[["a","b"]],"nodes":["a","b","x".repeat(4097)]})
    )
    .is_err());
    let e = handle_op(
        "step",
        &json!({"edges":[["a","b"]],"hub":{"x".repeat(5000):1.0}}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(
        "rank",
        &json!({"edges":[["x".repeat(4000),"b"]],"nodes":["a","b"]}),
    )
    .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let mut inp = json!({"edges":[["a","b"]]});
    inp["z".repeat(5000)] = json!(1);
    assert!(handle_op("rank", &inp).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn exact_and_optional_first75() {
    assert!(handle_op(
        "step",
        &json!({"edges":[["a","b"]],"hub":{"a":9007199254740993u64}})
    )
    .is_err());
    let e = handle_op("rank", &json!({"edges":"x","tol":"y"})).unwrap_err();
    assert!(e.message.contains("tol"), "{}", e.message);
    let e = handle_op("rank", &json!({"edges":"x","max_iter":"y"})).unwrap_err();
    assert!(e.message.contains("max_iter"), "{}", e.message);
    let e = handle_op("step", &json!({"edges":"x","hub":"y"})).unwrap_err();
    assert!(e.message.contains("hub"), "{}", e.message);
}
#[test]
fn direct_api_and_work_cap75() {
    // direct step(): negative hub weight must not yield negative authority
    let g = Graph {
        nodes: vec!["a".into(), "b".into()],
        edges: vec![(0, 1)],
        dupes: 0,
    };
    assert!(step(&g, &[-1.0, 0.0]).is_err());
    assert!(step(&g, &[f64::NAN, 0.0]).is_err());
    // direct step(): out-of-bounds edge index must error, not panic
    let g2 = Graph {
        nodes: vec!["a".into()],
        edges: vec![(0, 5)],
        dupes: 0,
    };
    assert!(step(&g2, &[1.0]).is_err());
    // work cap must count nodes: per-iteration O(nodes) work is not free
    let mut nodes: Vec<serde_json::Value> = (0..20000).map(|i| json!(format!("n{i}"))).collect();
    nodes.push(json!("a"));
    nodes.push(json!("b"));
    let e = handle_op(
        "rank",
        &json!({"edges":[["a","b"],["b","a"]],"nodes":nodes,"max_iter":1000}),
    )
    .unwrap_err();
    assert!(e.message.contains("work cap"), "{}", e.message);
}
#[test]
fn guard_property75() {
    let o = handle_op(
        "rank",
        &json!({"edges":[["a","d"],["b","d"],["c","d"],["d","a"]]}),
    )
    .unwrap();
    let rows = o["nodes"].as_array().unwrap();
    let na: f64 = rows
        .iter()
        .map(|r| r["authority"].as_f64().unwrap().powi(2))
        .sum::<f64>()
        .sqrt();
    let nh: f64 = rows
        .iter()
        .map(|r| r["hub"].as_f64().unwrap().powi(2))
        .sum::<f64>()
        .sqrt();
    assert!((na - 1.0).abs() < 1e-9 && (nh - 1.0).abs() < 1e-9);
    assert!(rows.iter().all(|r| r["authority"].as_f64().unwrap() >= 0.0));
}
