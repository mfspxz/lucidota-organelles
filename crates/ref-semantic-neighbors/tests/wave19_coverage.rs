use ref_semantic_neighbors::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
fn cos(a: serde_json::Value, b: serde_json::Value) -> f64 {
    handle_op("cosine", &json!({"a": a, "b": b})).unwrap()["cosine"]
        .as_f64()
        .unwrap()
}

#[test]
fn cosine_exact() {
    approx(cos(json!([1, 2, 2]), json!([1, 0, 0])), 1.0 / 3.0);
    approx(cos(json!([1, 2]), json!([3, 4])), 0.9838699100999074);
    approx(cos(json!([1, 0]), json!([0, 1])), 0.0);
    approx(cos(json!([1, 2]), json!([-2, -4])), -1.0);
}

#[test]
fn cosine_huge_and_tiny_scaled_not_null() {
    approx(cos(json!([1e308, 1e308]), json!([1e308, 1e308])), 1.0);
    approx(cos(json!([1e308, 0]), json!([0, 1e308])), 0.0);
    approx(cos(json!([1e-308, 0]), json!([1e-308, 0])), 1.0);
    let out = handle_op(
        "neighbors",
        &json!({"documents": {"a": [1e308, 1e308], "b": [1e308, 0], "c": [0, 1e308]},
                "doc_id": "a", "k": 2}),
    )
    .unwrap();
    assert_eq!(out["neighbors"][0]["id"], json!("b"));
    assert_eq!(out["neighbors"][1]["id"], json!("c"));
    approx(
        out["neighbors"][0]["score"].as_f64().unwrap(),
        std::f64::consts::FRAC_1_SQRT_2,
    );
}

#[test]
fn neighbors_exact_tie_by_id() {
    let out = handle_op(
        "neighbors",
        &json!({"documents": {"a": [1, 0], "b": [1, 1], "e": [2, 2], "c": [0, 1], "d": [-1, 0]},
                "doc_id": "a", "k": 3}),
    )
    .unwrap();
    let ids: Vec<&str> = out["neighbors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec!["b", "e", "c"]);
    approx(
        out["neighbors"][0]["score"].as_f64().unwrap(),
        std::f64::consts::FRAC_1_SQRT_2,
    );
    approx(out["neighbors"][2]["score"].as_f64().unwrap(), 0.0);
    assert_eq!(out["doc_id"], json!("a"));
    assert_eq!(out["n_documents"], json!(5));
}

#[test]
fn neighbors_default_k_five() {
    let mut docs = serde_json::Map::new();
    docs.insert("q".into(), json!([1, 0]));
    for i in 0..7 {
        docs.insert(format!("d{i}"), json!([1, i]));
    }
    let out = handle_op("neighbors", &json!({"documents": docs, "doc_id": "q"})).unwrap();
    assert_eq!(out["neighbors"].as_array().unwrap().len(), 5);
    assert_eq!(out["neighbors"][0]["id"], json!("d0"));
    assert_eq!(out["n_documents"], json!(8));
}

#[test]
fn cosine_malformed_rejected() {
    // Zip-truncation, empty and zero vectors have no cosine; 0.0 is a wrong value.
    assert!(handle_op("cosine", &json!({"a": [1, 0, 0], "b": [1, 0]})).is_err());
    assert!(handle_op("cosine", &json!({"a": [], "b": []})).is_err());
    assert!(handle_op("cosine", &json!({"a": [0, 0], "b": [1, 0]})).is_err());
    assert!(handle_op("cosine", &json!({"a": [1, "x"], "b": [1, 0]})).is_err());
    assert!(handle_op("cosine", &json!({"a": [1, 0]})).is_err());
    assert!(handle_op("bogus", &json!({})).is_err());
}

#[test]
fn neighbors_malformed_rejected() {
    let docs = json!({"a": [1, 0], "b": [0, 1]});
    for k in [
        json!("2"),
        json!(-1),
        json!(1.5),
        json!(0),
        json!(true),
        json!(null),
    ] {
        assert!(
            handle_op(
                "neighbors",
                &json!({"documents": docs, "doc_id": "a", "k": k})
            )
            .is_err(),
            "k={k}"
        );
    }
    assert!(handle_op("neighbors", &json!({"documents": docs, "doc_id": " "})).is_err());
    assert!(handle_op("neighbors", &json!({"documents": docs, "doc_id": "zz"})).is_err());
    assert!(handle_op(
        "neighbors",
        &json!({"documents": {"a": [1, 0], "b": [0, 1, 0]}, "doc_id": "a"})
    )
    .is_err());
    assert!(handle_op(
        "neighbors",
        &json!({"documents": {"a": [1, 0], " ": [0, 1]}, "doc_id": "a"})
    )
    .is_err());
    assert!(handle_op(
        "neighbors",
        &json!({"documents": {"a": [], "b": []}, "doc_id": "a"})
    )
    .is_err());
    assert!(handle_op(
        "neighbors",
        &json!({"documents": {"a": [0, 0], "b": [0, 1]}, "doc_id": "a"})
    )
    .is_err());
}
