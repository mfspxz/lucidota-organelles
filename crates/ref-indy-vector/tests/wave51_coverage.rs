use ref_indy_vector::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let r = handle_op("chunk", &json!({"text":"a b c"})).unwrap();
    assert_eq!(r["chunks"].as_array().unwrap().len(), 1);
    assert_eq!(r["chunks"][0]["source_ref"], json!({}));
    let r = handle_op(
        "learning_vector",
        &json!({"chunks":[{"chunk_id":"c1","text":"ENTITY"}]}),
    )
    .unwrap();
    assert_eq!(r["chunk_count"], 1);
    let r = handle_op(
        "lora_rows",
        &json!({"chunks":[{"chunk_id":"c1","text":"ENTITY"}],"limit":0}),
    )
    .unwrap();
    assert_eq!(r["rows"].as_array().unwrap().len(), 0);
    let r = handle_op("ontology_hits", &json!({"text":"law","terms":[]})).unwrap();
    assert_eq!(r["hits"], json!([]));
}
#[test]
fn unknown_fields_and_unknown_op() {
    assert!(handle_op("tokenize", &json!({"text":"a","bogus":1})).is_err());
    assert!(
        handle_op("chunk", &json!({"text":"a b","max_token":1})).is_err(),
        "typo max_tokens silently defaulted"
    );
    assert!(handle_op("ontology_hits", &json!({"text":"law","term":["LAW"]})).is_err());
    assert!(handle_op("learning_vector", &json!({"chunks":[],"bogus":1})).is_err());
    assert!(handle_op("lora_rows", &json!({"chunks":[],"limits":1})).is_err());
    assert!(handle_op("tokenize", &json!([1])).is_err());
    assert_eq!(
        handle_op("nope", &json!({"text":1})).unwrap_err().code,
        "not_found"
    );
}
#[test]
fn mistyped_optionals_not_defaulted() {
    for bad in [
        json!({"text":"a b","max_tokens":"1"}),
        json!({"text":"a b","max_tokens":1.5}),
        json!({"text":"a b","max_tokens":2,"overlap_tokens":"1"}),
        json!({"text":"a b","source_ref":"T"}),
    ] {
        assert!(handle_op("chunk", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"chunks":[],"limit":"1"}),
        json!({"chunks":[],"limit":-1}),
        json!({"chunks":[],"limit":1.5}),
        json!({"chunks":[],"source_ref":"T"}),
    ] {
        assert!(handle_op("lora_rows", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"text":"ENTITY","terms":"ENTITY"}),
        json!({"text":"ENTITY","terms":[1]}),
        json!({"text":"ENTITY","terms":null}),
    ] {
        assert!(handle_op("ontology_hits", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("learning_vector", &json!({"chunks":[],"source_ref":"T"})).is_err());
}
#[test]
fn term_and_chunk_identities_strict() {
    for terms in [
        json!(["ENTITY", "entity"]),
        json!(["ENTITY", "ENTITY"]),
        json!([""]),
        json!([" ENTITY"]),
        json!(["ENTITY "]),
    ] {
        assert!(
            handle_op("ontology_hits", &json!({"text":"ENTITY","terms":terms})).is_err(),
            "{terms}"
        );
    }
    for chunks in [
        json!([{"chunk_id":"c1","text":1}]),
        json!([{"chunk_id":"","text":"ENTITY"}]),
        json!([{"chunk_id":" c1","text":"ENTITY"}]),
        json!([{"chunk_id":1,"text":"ENTITY"}]),
        json!([{"text":"ENTITY"}]),
        json!(["x"]),
        json!([{"chunk_id":"c1","text":"ENTITY","chunk_index":"0"}]),
    ] {
        assert!(
            handle_op("learning_vector", &json!({"chunks":chunks})).is_err(),
            "{chunks}"
        );
    }
    assert!(handle_op("lora_rows", &json!({"chunks":[{"chunk_id":"c1","text":1}]})).is_err());
    assert!(handle_op(
        "lora_rows",
        &json!({"chunks":[{"chunk_id":1,"text":"ENTITY"}]})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    assert!(handle_op("tokenize", &json!({"text":"a".repeat(1_000_001)})).is_err());
    assert!(handle_op("chunk", &json!({"text":"a b","max_tokens":1_000_001})).is_err());
    let chunks: Vec<_> = (0..100_001)
        .map(|i| json!({"chunk_id":format!("c{i}"),"text":"ENTITY"}))
        .collect();
    assert!(handle_op("learning_vector", &json!({"chunks":chunks})).is_err());
    let terms: Vec<_> = (0..10_001).map(|i| format!("T{i}")).collect();
    assert!(handle_op("ontology_hits", &json!({"text":"ENTITY","terms":terms})).is_err());
}
#[test]
fn chunk_output_work_capped() {
    // 100_002 tokens, window 2 overlap 1 -> 100_001 chunks of output.
    let text = vec!["a"; 100_002].join(" ");
    assert!(handle_op(
        "chunk",
        &json!({"text":text,"max_tokens":2,"overlap_tokens":1})
    )
    .is_err());
    // Ontology scan work: terms x text chars bounded.
    let terms: Vec<_> = (0..1000).map(|i| format!("TERM{i}")).collect();
    assert!(handle_op(
        "ontology_hits",
        &json!({"text":"x ".repeat(20_000),"terms":terms})
    )
    .is_err());
}
