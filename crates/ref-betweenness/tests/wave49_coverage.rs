use ref_betweenness::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let v = handle_op("betweenness", &json!({"n":3,"edges":[[0,1],[1,2]]})).unwrap();
    assert_eq!(v["scores"], json!([0.0, 1.0, 0.0]));
    // Duplicate/self edges dropped (pre-existing).
    let v = handle_op(
        "betweenness",
        &json!({"n":3,"edges":[[0,1],[1,0],[1,1],[1,2]]}),
    )
    .unwrap();
    assert_eq!(v["scores"], json!([0.0, 1.0, 0.0]));
    let v = handle_op("betweenness", &json!({"n":0,"edges":[]})).unwrap();
    assert_eq!(v["scores"], json!([]));
}
#[test]
fn unknown_and_mistyped_optionals_rejected() {
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1]],"bogus":1})).is_err());
    // Mistyped epsilon/delta/seed silently fell back to defaults.
    assert!(handle_op(
        "betweenness",
        &json!({"n":2,"edges":[[0,1]],"epsilon":"0.1"})
    )
    .is_err());
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1]],"delta":"x"})).is_err());
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1]],"seed":-1})).is_err());
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1]],"seed":"7"})).is_err());
    assert!(handle_op("betweenness", &json!([2])).is_err(), "non-object");
    assert_eq!(
        handle_op("betweennesss", &json!({})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn all_isolated_and_huge_epsilon_not_nan_null() {
    // take=0 -> scale = 0/0 = NaN -> scores serialized as null.
    let v = handle_op("betweenness", &json!({"n":3,"edges":[]})).unwrap();
    assert_eq!(v["scores"], json!([0.0, 0.0, 0.0]));
    assert_eq!(v["n_sources"], 0);
    let v = handle_op(
        "betweenness",
        &json!({"n":3,"edges":[[0,1],[1,2]],"epsilon":1e308}),
    )
    .unwrap();
    assert_eq!(v["scores"], json!([0.0, 0.0, 0.0]));
}
#[test]
fn unbounded_edges_and_work_capped() {
    let edges: Vec<_> = (0..100_001).map(|_| json!([0, 1])).collect();
    assert!(handle_op("betweenness", &json!({"n":2,"edges":edges})).is_err());
    // Tiny epsilon -> every node a source: Brandes O(n*(n+e)) unbounded.
    let edges: Vec<_> = (0..4999).map(|i| json!([i, i + 1])).collect();
    assert!(handle_op(
        "betweenness",
        &json!({"n":5000,"edges":edges,"epsilon":0.001})
    )
    .is_err());
}
#[test]
fn node_metadata_strictly_validated() {
    let base = |extra: serde_json::Value| {
        let mut v = json!({"n":2,"edges":[[0,1]]});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        handle_op("betweenness", &v)
    };
    assert!(base(json!({"node_types":[0]})).is_err(), "length mismatch");
    assert!(
        base(json!({"node_types":[0,"x"]})).is_err(),
        "mistyped entry -> 0"
    );
    assert!(
        base(json!({"node_types":[0,256]})).is_err(),
        "truncated as u8"
    );
    assert!(
        base(json!({"node_types":"x"})).is_err(),
        "non-array ignored"
    );
    assert!(base(json!({"node_ids":["a"]})).is_err(), "length mismatch");
    assert!(base(json!({"node_ids":["a","a"]})).is_err(), "duplicate id");
    assert!(base(json!({"node_ids":["a"," b"]})).is_err(), "padded id");
    assert!(
        base(json!({"node_ids":["a",7]})).is_err(),
        "mistyped id -> empty"
    );
    assert!(
        base(json!({"type_names":[7]})).is_err(),
        "mistyped type name -> ?"
    );
    assert!(
        base(json!({"type_names":"x"})).is_err(),
        "non-array ignored"
    );
}
#[test]
fn edge_predicate_strictly_validated() {
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1,"1"]]})).is_err());
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1,256]]})).is_err());
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1,-1]]})).is_err());
    assert!(handle_op("betweenness", &json!({"n":2,"edges":[[0,1,1.5]]})).is_err());
}
