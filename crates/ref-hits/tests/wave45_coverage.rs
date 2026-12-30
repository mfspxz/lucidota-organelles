use ref_hits::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // absent tol/max_iter defaults, duplicate edges counted not hidden
    let o = handle_op("rank", &json!({"edges":[["a","b"],["a","b"],["b","a"]]})).unwrap();
    assert_eq!(o["converged"], json!(true));
    assert_eq!(o["duplicate_edges_dropped"], json!(1));
    let o = handle_op(
        "rank",
        &json!({"edges":[{"from":"a","to":"b"}],"tol":0.001,"max_iter":50}),
    )
    .unwrap();
    assert_eq!(o["tol"], json!(0.001));
}
#[test]
fn unknown_fields_rejected() {
    // typo'd tol silently fell back to 1e-12
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"toll":0.5})).is_err());
    assert!(handle_op("step", &json!({"edges":[["a","b"]],"hub":{"a":1.0},"zz":1})).is_err());
    // extra edge-object fields (e.g. weight) silently dropped: HITS here is unweighted
    assert!(handle_op("rank", &json!({"edges":[{"from":"a","to":"b","weight":9}]})).is_err());
}
#[test]
fn mistyped_optionals_rejected() {
    // mistyped tol/max_iter silently defaulted via unwrap_or
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"tol":"0.1"})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"tol":null})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"max_iter":1.5})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"max_iter":"10"})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"nodes":null})).is_err());
}
#[test]
fn padded_blank_duplicate_nodes_rejected() {
    // padded id is a distinct node, silently splitting identity
    assert!(handle_op("rank", &json!({"edges":[[" a","b"]]})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"nodes":["a","b"," "]})).is_err());
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"nodes":["a","b",""]})).is_err());
    // duplicate declared nodes silently deduplicated
    assert!(handle_op("rank", &json!({"edges":[["a","b"]],"nodes":["a","b","a"]})).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let edges: Vec<serde_json::Value> = (0..100_001)
        .map(|i| json!([format!("n{i}"), "hub"]))
        .collect();
    assert!(handle_op("rank", &json!({"edges":edges})).is_err());
    // work cap: max_iter * edges worst-case sweeps
    let edges: Vec<serde_json::Value> = (0..20_001)
        .map(|i| json!([format!("n{i}"), "hub"]))
        .collect();
    assert!(handle_op("rank", &json!({"edges":edges})).is_err());
}
#[test]
fn hub_weight_overflow_scaled() {
    // two 1e308 hub weights summed to inf -> degenerate-graph error before
    let o = handle_op(
        "step",
        &json!({"edges":[["a","d"],["b","d"]],"hub":{"a":1e308,"b":1e308}}),
    )
    .unwrap();
    assert!((o["authority"]["d"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    assert!((o["hub"]["a"].as_f64().unwrap() - 1.0 / 2f64.sqrt()).abs() < 1e-12);
    // unknown op already not_found; non-object rejected
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("rank", &json!([])).is_err());
}
