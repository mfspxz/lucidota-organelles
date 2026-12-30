//! Wave31 coverage: exact values + fail-closed bounds (HOLD Jan1).
use ref_bm25::{handle_op, idf, rank, tokenize};
use serde_json::json;

fn docs_json() -> serde_json::Value {
    json!([
        {"id": "d1", "text": "the quick brown fox"},
        {"id": "d2", "text": "the lazy dog sleeps"},
        {"id": "d3", "text": "quick quick hare runs quick"}
    ])
}

#[test]
fn exact_scores_idf() {
    let o = handle_op(
        "rank",
        &json!({"documents": docs_json(), "query": "quick fox"}),
    )
    .unwrap();
    assert_eq!(o["query_terms"], json!(["quick", "fox"]));
    assert!((o["avg_doc_len"].as_f64().unwrap() - 13.0 / 3.0).abs() < 1e-15);
    let r = o["results"].as_array().unwrap();
    assert_eq!(r[0]["id"], "d1");
    assert!((r[0]["score"].as_f64().unwrap() - 1.4979718567712423).abs() < 1e-12);
    assert_eq!(r[1]["id"], "d3");
    assert!((r[1]["score"].as_f64().unwrap() - 0.7150055210865979).abs() < 1e-12);
    assert_eq!(r[2]["score"], 0.0);
    assert!((idf(3, 2).unwrap() - 0.47000362924573563).abs() < 1e-15);
    assert!((idf(3, 1).unwrap() - 0.9808292530117263).abs() < 1e-15);
}

#[test]
fn mistyped_optionals_rejected_absent_defaults() {
    for bad in [
        json!({"documents": docs_json(), "query": "quick", "k1": "x"}),
        json!({"documents": docs_json(), "query": "quick", "b": true}),
        json!({"documents": docs_json(), "query": "quick", "top_k": -1}),
        json!({"documents": docs_json(), "query": "quick", "top_k": 1.5}),
        json!({"documents": docs_json(), "query": "quick", "top_k": "3"}),
    ] {
        assert!(handle_op("rank", &bad).is_err(), "{bad}");
    }
    let o = handle_op("rank", &json!({"documents": docs_json(), "query": "quick"})).unwrap();
    assert_eq!(o["k1"], 1.2);
    assert_eq!(o["b"], 0.75);
    assert_eq!(o["results"].as_array().unwrap().len(), 3);
}

#[test]
fn k1_and_topk_bounds() {
    let docs = vec![
        ("d1".to_string(), "quick fox".to_string()),
        ("d3".to_string(), "quick quick quick".to_string()),
    ];
    // Huge finite k1 overflowed contribution to inf/inf = NaN (sort panic).
    assert!(rank(&docs, "quick", 1.79e308, 0.75, 10).is_err());
    assert!(rank(&docs, "quick", 1000.1, 0.75, 10).is_err());
    assert!(rank(&docs, "quick", 1000.0, 0.75, 10).is_ok());
    assert!(handle_op(
        "rank",
        &json!({"documents": docs_json(), "query": "quick", "top_k": 10001})
    )
    .is_err());
}

#[test]
fn documents_bounds() {
    let many: Vec<serde_json::Value> = (0..5001)
        .map(|i| json!({"id": format!("d{i}"), "text": "x"}))
        .collect();
    assert!(handle_op("rank", &json!({"documents": many, "query": "x"})).is_err());
    let long_id = "x".repeat(257);
    assert!(handle_op(
        "rank",
        &json!({"documents": [{"id": long_id, "text": "x"}], "query": "x"})
    )
    .is_err());
    let long_text = "x ".repeat(50_001);
    assert!(handle_op(
        "rank",
        &json!({"documents": [{"id": "a", "text": long_text}], "query": "x"})
    )
    .is_err());
    let long_query = (0..1001)
        .map(|i| format!("t{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(handle_op(
        "rank",
        &json!({"documents": docs_json(), "query": long_query})
    )
    .is_err());
}

#[test]
fn tokenize_and_query_dedup() {
    assert_eq!(tokenize("Quick, QUICK fox!"), vec!["quick", "quick", "fox"]);
    assert_eq!(tokenize("café42 x_y"), vec!["café42", "x", "y"]);
    let o = handle_op(
        "rank",
        &json!({"documents": docs_json(), "query": "Quick, QUICK fox!"}),
    )
    .unwrap();
    assert_eq!(o["query_terms"], json!(["quick", "fox"]));
}

#[test]
fn idf_bounds_exact() {
    assert!((idf(100, 1).unwrap() - 4.209655408733095).abs() < 1e-12);
    assert!((idf(1, 1).unwrap() - (4.0f64 / 3.0).ln()).abs() < 1e-15);
    assert!(idf(0, 0).is_err());
    assert!(handle_op("idf", &json!({"doc_count": "3", "doc_freq": 1})).is_err());
    assert!(handle_op("rank", &json!([])).is_err());
}
