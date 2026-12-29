// Wave6 thin-coverage: ref-indy-vector had 1 manifest test / 321 src LOC.
use ref_indy_vector::handle_op;
use serde_json::json;

#[test]
fn tokenize_spans_exact() {
    let r = handle_op("tokenize", &json!({"text": "  hello  world\tfoo"})).unwrap();
    assert_eq!(
        r["tokens"],
        json!([
            {"token": "hello", "start": 2, "end": 7},
            {"token": "world", "start": 9, "end": 14},
            {"token": "foo", "start": 15, "end": 18}
        ])
    );
    let r = handle_op("tokenize", &json!({"text": "   "})).unwrap();
    assert_eq!(r["tokens"], json!([]));
}

#[test]
fn chunk_overlap_windows_and_stable_ids() {
    let inp = json!({"text": "a b c d e", "max_tokens": 2, "overlap_tokens": 1,
                     "source_ref": {"title": "T"}});
    let r = handle_op("chunk", &inp).unwrap();
    let chunks = r["chunks"].as_array().unwrap();
    assert_eq!(chunks.len(), 4);
    assert_eq!(chunks[0]["text"], "a b");
    assert_eq!(chunks[1]["text"], "b c");
    assert_eq!(chunks[3]["text"], "d e");
    assert_eq!(chunks[0]["token_count"], 2);
    let id = chunks[0]["chunk_id"].as_str().unwrap();
    assert!(id.starts_with("chunk:") && id.len() == 30, "{id}");
    // Deterministic: same input, same ids; different source, different id.
    let r2 = handle_op("chunk", &inp).unwrap();
    assert_eq!(r, r2);
    let mut other = inp.clone();
    other["source_ref"] = json!({"title": "U"});
    let r3 = handle_op("chunk", &other).unwrap();
    assert_ne!(r3["chunks"][0]["chunk_id"], r["chunks"][0]["chunk_id"]);
}

#[test]
fn chunk_empty_and_validation() {
    let r = handle_op("chunk", &json!({"text": "", "max_tokens": 5})).unwrap();
    assert_eq!(r["chunks"].as_array().unwrap().len(), 1);
    assert_eq!(r["chunks"][0]["token_count"], 0);
    assert_eq!(r["chunks"][0]["text"], "");
    assert!(handle_op(
        "chunk",
        &json!({"text": "a b", "max_tokens": 2, "overlap_tokens": 2})
    )
    .is_err());
    assert!(handle_op("chunk", &json!({"text": "a b", "max_tokens": 0})).is_err());
}

#[test]
fn ontology_hits_word_boundaries() {
    let r = handle_op(
        "ontology_hits",
        &json!({"text": "Entity entity ENTITYX law LAW."}),
    )
    .unwrap();
    assert_eq!(
        r["hits"],
        json!([{"term": "ENTITY", "count": 2}, {"term": "LAW", "count": 2}])
    );
    let r = handle_op(
        "ontology_hits",
        &json!({"text": "Foo foo2 foo", "terms": ["foo"]}),
    )
    .unwrap();
    assert_eq!(r["hits"], json!([{"term": "FOO", "count": 2}]));
}

#[test]
fn learning_vector_aggregates_hits() {
    let r = handle_op(
        "learning_vector",
        &json!({"chunks": [
                    {"chunk_id": "c1", "text": "ENTITY LAW"},
                    {"chunk_id": "c2", "text": "entity"}],
                "source_ref": {"title": "T"}}),
    )
    .unwrap();
    assert_eq!(r["chunk_count"], 2);
    assert_eq!(
        r["ontology_hits"],
        json!([{"term": "ENTITY", "count": 2}, {"term": "LAW", "count": 1}])
    );
    assert!(r["source_id"].as_str().unwrap().starts_with("book:"));
    assert_eq!(r["canonical_graph_writes_performed"], false);
    assert_eq!(r["model_calls_performed"], false);
    let jz = r["jzloads"].as_array().unwrap();
    assert_eq!(jz[0]["kind"], "OBJECT");
    assert_eq!(jz[1]["kind"], "EVENT");
    assert_eq!(jz[1]["ontology_hit_count"], 3);
}

#[test]
fn lora_rows_limit_and_none_terms() {
    let inp = json!({"chunks": [
                        {"chunk_id": "c1", "text": "ENTITY stuff"},
                        {"chunk_id": "c2", "text": "nothing here"}],
                     "source_ref": {"title": "T"}});
    let r = handle_op("lora_rows", &inp).unwrap();
    let rows = r["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows[0]["output"]
        .as_str()
        .unwrap()
        .contains("ontology_terms=ENTITY"));
    assert!(rows[1]["output"]
        .as_str()
        .unwrap()
        .contains("ontology_terms=NONE"));
    let mut limited = inp.clone();
    limited["limit"] = json!(1);
    let r = handle_op("lora_rows", &limited).unwrap();
    assert_eq!(r["rows"].as_array().unwrap().len(), 1);
    assert!(handle_op("nope", &json!({})).is_err());
}
