use ref_retrieval_eval::{handle_op, manifest, HitSummary};
use serde_json::json;
#[test]
fn valid_semantics_preserved82() {
    let v = handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],
        "vectors":[[1.0,0.0],[0.0,1.0]],"query_id":"a"}),
    )
    .unwrap();
    assert_eq!(v["top"][0]["id"], json!("a"));
    assert_eq!(v["tie_size"], json!(1));
    let v = handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"],
        "fts_phrase":["b","a"]}]}),
    )
    .unwrap();
    assert_eq!(v["n_queries"], json!(1));
    assert_eq!(v["per_query"][0]["rank_fts_phrase"], json!(2));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded82() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let sr = &m["contracts"][0]["input_schema"];
    for k in ["ids", "vectors", "query_index", "query_id", "keep", "model"] {
        assert!(sr["properties"].get(k).is_some(), "{k}");
    }
    let ev = &m["contracts"][1]["input_schema"];
    for k in ["queries", "groups", "name", "seed"] {
        assert!(ev["properties"].get(k).is_some(), "{k}");
    }
    let mut i = json!({"queries":[{"chunk_id":"a","answer_ids":["a"]}]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("eval", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn identity_bounds_and_total_budget82() {
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids":["a".repeat(5000)],
        "vectors":[[1.0]],"query_index":0})
    )
    .is_err());
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids":["a"],"vectors":[[1.0]],
        "query_index":0,"model":"m".repeat(5000)})
    )
    .is_err());
    assert!(handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a\u{1}b",
        "answer_ids":["a"]}]})
    )
    .is_err());
    assert!(handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"]}],
        "groups":{"g".repeat(5000):"x"}})
    )
    .is_err());
    // Total identity chars across an eval was unbudgeted.
    let ids: Vec<String> = (0..300)
        .map(|i| format!("n{i:03}{}", "x".repeat(3996)))
        .collect();
    assert!(handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"],
        "fts_phrase":ids}]})
    )
    .is_err());
    let ids: Vec<String> = (0..300)
        .map(|i| format!("n{i:03}{}", "x".repeat(3996)))
        .collect();
    let vectors: Vec<_> = (0..300).map(|_| json!([1.0])).collect();
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids":ids,"vectors":vectors,
        "query_index":0})
    )
    .is_err());
}
#[test]
fn validation_order_optionals_first82() {
    let e = handle_op(
        "self_retrieval",
        &json!({"ids":[42],"vectors":[[1.0]],"keep":0}),
    )
    .unwrap_err();
    assert!(e.message.contains("keep"), "{}", e.message);
    let e = handle_op(
        "self_retrieval",
        &json!({"ids":[42],"vectors":[[1.0]],"model":42}),
    )
    .unwrap_err();
    assert!(e.message.contains("model"), "{}", e.message);
    let e = handle_op(
        "self_retrieval",
        &json!({"ids":[42],"vectors":[[1.0]],"query_index":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("query_index"), "{}", e.message);
    let e = handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":42,"answer_ids":["a"]}],"name":42}),
    )
    .unwrap_err();
    assert!(e.message.contains("name"), "{}", e.message);
    let e = handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":42,"answer_ids":["a"],"query_id":42}]}),
    )
    .unwrap_err();
    assert!(e.message.contains("query_id"), "{}", e.message);
}
#[test]
fn exact_integer_ragged_shape_and_direct_rank0_82() {
    // Integer vector components beyond 2^53 rounded silently.
    assert!(handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],
        "vectors":[[9007199254740993u64],[1]],"query_index":0})
    )
    .is_err());
    // Ragged rows were fully converted before the shape check.
    let e = handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],
        "vectors":[[1.0],["x","y"]],"query_index":0}),
    )
    .unwrap_err();
    assert!(e.message.contains("ragged"), "{}", e.message);
    // Direct-API rank 0 produced infinite MRR.
    let s = HitSummary::from_ranks(&[Some(0), Some(1)]);
    assert!(s.mrr.is_finite(), "{}", s.mrr);
    assert_eq!(s.hit_at_1, 1);
    assert!((s.mrr - 0.5).abs() < 1e-12);
    assert_eq!(s.mean_hit_rank, Some(1.0));
}
#[test]
fn absent_defaults_guard82() {
    // Absent model/name/seed default to "supplied"; absent lists are empty;
    // keep defaults and query_id selection preserved.
    let v = handle_op(
        "eval",
        &json!({"queries":[{"chunk_id":"a","answer_ids":["a"]}]}),
    )
    .unwrap();
    assert_eq!(v["name"], json!("supplied"));
    assert_eq!(v["eval_seed"], json!("supplied"));
    assert_eq!(v["per_query"][0]["model"], json!("supplied"));
    assert_eq!(v["per_query"][0]["query_id"], json!("a"));
    let v = handle_op(
        "self_retrieval",
        &json!({"ids":["a","b"],
        "vectors":[[1.0,0.0],[1.0,0.0]],"query_id":"b"}),
    )
    .unwrap();
    assert_eq!(v["tie_size"], json!(2));
    assert_eq!(v["top"].as_array().unwrap().len(), 2);
}
