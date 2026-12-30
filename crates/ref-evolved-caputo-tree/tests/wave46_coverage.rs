use ref_evolved_caputo_tree::handle_op;
use serde_json::json;
fn tree() -> serde_json::Value {
    json!({"nodes": {"r": [0, 0], "a": [3, 4], "b": [6, 8]},
           "edge_sequence": [["r", "a"], ["a", "b"]], "root": "r"})
}
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op("gamma", &json!({"z":2,"bogus":1})).is_err());
    let mut t = tree();
    t["path_wieght"] = json!(0.0);
    assert!(
        handle_op("contributions", &t).is_err(),
        "typo path_weight silently defaulted"
    );
    assert!(handle_op(
        "derivative",
        &json!({"values":[0,1],"alpha":0.5,"window_siz":2})
    )
    .is_err());
    assert!(
        handle_op("contributions", &json!([1])).is_err(),
        "non-object"
    );
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("gammaa", &json!({"z":2})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn padded_nodes_and_malformed_unused_node_rejected() {
    let t = json!({"nodes":{" r":[0,0],"a":[3,4]},"edge_sequence":[[" r","a"]],"root":" r"});
    assert!(
        handle_op("contributions", &t).is_err(),
        "padded node/root identity"
    );
    let mut t = tree();
    t["nodes"]["unused"] = json!("not-a-point");
    assert!(
        handle_op("contributions", &t).is_err(),
        "malformed unused node silently ignored"
    );
    let mut t = tree();
    t["nodes"]["unused"] = json!([1, 2, 3]);
    assert!(
        handle_op("contributions", &t).is_err(),
        "unused node wrong arity"
    );
}
#[test]
fn work_caps_contributions_derivative() {
    let n = 1500usize;
    let mut nodes = serde_json::Map::new();
    for i in 0..n {
        nodes.insert(format!("n{i}"), json!([i as f64, 0]));
    }
    let edges: Vec<serde_json::Value> = (0..7000)
        .map(|i| json!([format!("n{}", i % (n - 1)), format!("n{}", i % (n - 1) + 1)]))
        .collect();
    let t = json!({"nodes": nodes, "edge_sequence": edges, "root": "n0"});
    assert!(
        handle_op("contributions", &t).is_err(),
        "edges*nodes BFS work cap"
    );
    let values: Vec<f64> = (0..5000).map(|i| i as f64).collect();
    assert!(
        handle_op("derivative", &json!({"values":values,"alpha":0.5})).is_err(),
        "derivative quadratic work cap"
    );
    // Windowed derivative within cap still works.
    let values: Vec<f64> = (0..5000).map(|i| i as f64).collect();
    assert!(handle_op(
        "derivative",
        &json!({"values":values,"alpha":0.5,"window_size":10})
    )
    .is_ok());
}
#[test]
fn tiny_alpha_and_negative_zero() {
    // Before fix: gamma(alpha)=inf -> phi/inf=0 -> 0/0 NaN weights as null.
    // Gamma factor cancels in normalization, so weights are finite now.
    let out = handle_op("weights", &json!({"num_steps":3,"alpha":5e-324})).unwrap();
    let w = out["weights"].as_array().unwrap();
    assert!(
        w.iter().all(|v| v.as_f64().is_some_and(|f| f.is_finite())),
        "{w:?}"
    );
    assert!((w.iter().map(|v| v.as_f64().unwrap()).sum::<f64>() - 1.0).abs() < 1e-12);
    let mut t = tree();
    t["path_weight"] = json!(-0.0);
    let out = handle_op("contributions", &t).unwrap();
    assert!(
        !out["path"][0].as_f64().unwrap().is_sign_negative(),
        "-0.0 path"
    );
    let out = handle_op("derivative", &json!({"values":[0.0,-0.0],"alpha":1})).unwrap();
    assert!(
        !out["derivative"][1].as_f64().unwrap().is_sign_negative(),
        "-0.0 derivative"
    );
}
#[test]
fn empty_input_still_validates_params() {
    let mut t = tree();
    t["edge_sequence"] = json!([]);
    t["alpha"] = json!(5);
    assert!(
        handle_op("cost", &t).is_err(),
        "cost alpha bypassed on empty edges"
    );
    assert!(
        handle_op("derivative", &json!({"values":[],"alpha":5})).is_err(),
        "derivative alpha bypassed on empty values"
    );
    assert!(
        handle_op(
            "derivative",
            &json!({"values":[],"alpha":0.5,"window_size":"2"})
        )
        .is_err(),
        "window_size bypassed on empty values"
    );
    let mut t = tree();
    t["edge_sequence"] = json!([]);
    assert_eq!(
        handle_op("cost", &t).unwrap()["cost"],
        json!(0.0),
        "valid empty cost preserved"
    );
    assert_eq!(
        handle_op("derivative", &json!({"values":[],"alpha":0.5})).unwrap()["derivative"],
        json!([])
    );
}
