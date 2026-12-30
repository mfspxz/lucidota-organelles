//! Wave62 coverage: unknown fields/op, bounds before conversion,
//! integral-float counts, canonical doc ids (HOLD Jan1).
use ref_bm25::{handle_op, manifest};
use serde_json::json;

fn docs() -> serde_json::Value {
    json!([
        {"id": "d1", "text": "the quick brown fox"},
        {"id": "d2", "text": "the lazy dog sleeps"},
        {"id": "d3", "text": "quick quick hare runs quick"}
    ])
}

#[test]
fn valid_semantics_preserved() {
    let o = handle_op("rank", &json!({"documents": docs(), "query": "quick fox"})).unwrap();
    assert_eq!(o["k1"], 1.2);
    assert_eq!(o["b"], 0.75);
    assert_eq!(o["results"][0]["id"], "d1");
    // Internal spaces in doc ids are legitimate identities.
    let o = handle_op(
        "rank",
        &json!({"documents": [{"id": "my doc", "text": "quick"}], "query": "quick"}),
    )
    .unwrap();
    assert_eq!(o["results"][0]["id"], "my doc");
}

#[test]
fn unknown_fields_rejected() {
    // Typo'd "topk" silently fell back to the default; per-document and
    // idf extras were ignored; schemas were bare {"type":"object"}.
    assert!(handle_op(
        "rank",
        &json!({"documents": docs(), "query": "quick", "topk": 1})
    )
    .is_err());
    assert!(handle_op(
        "rank",
        &json!({"documents": [{"id": "d1", "text": "quick", "title": "x"}], "query": "quick"})
    )
    .is_err());
    assert!(handle_op("idf", &json!({"doc_count": 3, "doc_freq": 1, "n": 3})).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["required"].is_array(), "{}", c.op);
    }
}

#[test]
fn unknown_op_not_found_before_shape() {
    let e = handle_op("rankk", &json!([])).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("rank", &json!([])).unwrap_err();
    assert_eq!(e.code, "rejected");
}

#[test]
fn bounds_before_conversion() {
    // The 5000-doc cap fired only after cloning every document: a
    // mistyped tail masked the cap with a shape error.
    let mut many: Vec<serde_json::Value> = (0..5000)
        .map(|i| json!({"id": format!("d{i}"), "text": "x"}))
        .collect();
    many.push(json!({"id": 42, "text": "x"}));
    let e = handle_op("rank", &json!({"documents": many, "query": "x"})).unwrap_err();
    assert!(e.message.contains("5000"), "{}", e.message);
    // Query byte length was unbounded (tokenized fully before term cap).
    let e = handle_op(
        "rank",
        &json!({"documents": docs(), "query": "x ".repeat(60_000)}),
    )
    .unwrap_err();
    assert!(e.message.contains("query"), "{}", e.message);
}

#[test]
fn integral_float_counts_accepted() {
    // JSON producers emitting 2.0 for counts were refused outright.
    let o = handle_op(
        "rank",
        &json!({"documents": docs(), "query": "quick", "top_k": 2.0}),
    )
    .unwrap();
    assert_eq!(o["results"].as_array().unwrap().len(), 2);
    let o = handle_op("idf", &json!({"doc_count": 3.0, "doc_freq": 1.0})).unwrap();
    assert_eq!(o["doc_count"], 3);
    assert!(handle_op(
        "rank",
        &json!({"documents": docs(), "query": "quick", "top_k": 2.5})
    )
    .is_err());
    assert!(handle_op("idf", &json!({"doc_count": 3.5, "doc_freq": 1})).is_err());
}

#[test]
fn canonical_doc_ids() {
    // Padded/blank/control ids were distinct identities, bypassing the
    // duplicate-id guard.
    for id in [" d1", "d1 ", "   ", "d\t1"] {
        assert!(
            handle_op(
                "rank",
                &json!({"documents": [{"id": id, "text": "quick"}], "query": "quick"})
            )
            .is_err(),
            "{id:?}"
        );
    }
    assert!(handle_op(
        "rank",
        &json!({"documents": [
            {"id": "d1", "text": "quick"}, {"id": " d1", "text": "fox"}],
            "query": "quick"})
    )
    .is_err());
}
