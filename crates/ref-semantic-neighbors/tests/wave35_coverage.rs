use ref_semantic_neighbors::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn unknown_stray_nonobject_rejected() {
    assert!(handle_op("cosine", &json!({"a":[1,0],"b":[0,1],"k":2})).is_err());
    assert!(handle_op(
        "neighbors",
        &json!({"documents":{"a":[1,0],"b":[0,1]},"doc_id":"a","kk":1})
    )
    .is_err());
    assert!(handle_op(
        "neighbors",
        &json!({"documents":{"a":[1,0]},"doc_id":"a","a":[1]})
    )
    .is_err());
    assert!(handle_op("cosine", &json!([1, 0])).is_err());
}
#[test]
fn unbounded_rejected() {
    let mut docs = serde_json::Map::new();
    for i in 0..100_001 {
        docs.insert(format!("d{i}"), json!([1, 0]));
    }
    assert!(handle_op("neighbors", &json!({"documents":docs,"doc_id":"d0"})).is_err());
    let big = vec![1.0; 1_000_001];
    assert!(handle_op("cosine", &json!({"a":big,"b":vec![1.0;1_000_001]})).is_err());
}
#[test]
fn negative_zero_cosine_normalized() {
    let out = handle_op("cosine", &json!({"a":[-0.0,1],"b":[1,-0.0]})).unwrap();
    let v = out["cosine"].as_f64().unwrap();
    approx(v, 0.0);
    assert!(v.is_sign_positive(), "{v}");
    let out = handle_op(
        "neighbors",
        &json!({"documents":{"a":[-0.0,1],"b":[1,-0.0]},"doc_id":"a"}),
    )
    .unwrap();
    assert!(out["neighbors"][0]["score"]
        .as_f64()
        .unwrap()
        .is_sign_positive());
}
#[test]
fn exact_edges() {
    approx(
        handle_op("cosine", &json!({"a":[3,4],"b":[4,-3]})).unwrap()["cosine"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    approx(
        handle_op("cosine", &json!({"a":[2],"b":[-3]})).unwrap()["cosine"]
            .as_f64()
            .unwrap(),
        -1.0,
    );
    approx(
        handle_op("cosine", &json!({"a":[1e308,1e-308],"b":[1e-308,1e308]})).unwrap()["cosine"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    let out = handle_op(
        "neighbors",
        &json!({"documents":{"a":[1,0]},"doc_id":"a","k":99}),
    )
    .unwrap();
    assert_eq!(out["neighbors"].as_array().unwrap().len(), 0);
    assert_eq!(out["n_documents"], json!(1));
}
#[test]
fn spaced_id_exact_and_zero_other_rejected() {
    let out = handle_op(
        "neighbors",
        &json!({"documents":{" a":[1,0],"b":[0,1]},"doc_id":" a"}),
    )
    .unwrap();
    assert_eq!(out["neighbors"][0]["id"], json!("b"));
    assert!(handle_op(
        "neighbors",
        &json!({"documents":{"a":[1,0],"b":[0,0],"c":[1,1]},"doc_id":"a","k":1})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("bogus", &json!({"a":"x"})).unwrap_err().code,
        "not_found"
    );
}
