use ref_indy_vector::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved83() {
    let v = handle_op("tokenize", &json!({"text":"a bb"})).unwrap();
    assert_eq!(v["tokens"][1]["start"], json!(2));
    let v = handle_op("ontology_hits", &json!({"text":"law and LAW"})).unwrap();
    assert_eq!(v["hits"][0]["count"], json!(2));
}
#[test]
fn manifest_schemas_closed_and_echo_bounded83() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let get = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    // source_ref has an absent default; schema must not require it.
    assert_eq!(get("learning_vector")["required"], json!(["chunks"]));
    assert_eq!(get("lora_rows")["required"], json!(["chunks"]));
    assert!(get("chunk")["properties"].get("max_tokens").is_some());
    assert!(get("lora_rows")["properties"].get("limit").is_some());
    let mut i = json!({"text":"a"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("tokenize", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn identity_bounds_and_passthrough_budget83() {
    assert!(handle_op(
        "ontology_hits",
        &json!({"text":"x","terms":["a".repeat(5000)]})
    )
    .is_err());
    assert!(handle_op("ontology_hits", &json!({"text":"x","terms":["A\u{1}B"]})).is_err());
    assert!(handle_op(
        "learning_vector",
        &json!({"chunks":[{"chunk_id":"c".repeat(5000),"text":"x"}]})
    )
    .is_err());
    assert!(handle_op(
        "learning_vector",
        &json!({"chunks":[{"chunk_id":"c\u{1}d","text":"x"}]})
    )
    .is_err());
    // Total term chars unbudgeted.
    let terms: Vec<String> = (0..300)
        .map(|i| format!("t{i:03}{}", "x".repeat(3996)))
        .collect();
    assert!(handle_op("ontology_hits", &json!({"text":"x","terms":terms})).is_err());
    // source_ref passthrough total size / depth unbudgeted (recursive hashing).
    assert!(handle_op(
        "chunk",
        &json!({"text":"hi","source_ref":{"blob":"x".repeat(1_100_000)}})
    )
    .is_err());
    let mut deep = json!({"leaf":1});
    for _ in 0..200 {
        deep = json!({"a":deep});
    }
    assert!(handle_op("chunk", &json!({"text":"hi","source_ref":deep})).is_err());
}
#[test]
fn validation_order_optionals_first83() {
    let big = "x".repeat(1_000_001);
    let e = handle_op("chunk", &json!({"text":big,"max_tokens":"x"})).unwrap_err();
    assert!(e.message.contains("max_tokens"), "{}", e.message);
    let e = handle_op(
        "chunk",
        &json!({"text":"x".repeat(1_000_001),"source_ref":"x"}),
    )
    .unwrap_err();
    assert!(e.message.contains("source_ref"), "{}", e.message);
    let e = handle_op("learning_vector", &json!({"chunks":[{}],"terms":[1]})).unwrap_err();
    assert!(e.message.contains("string array"), "{}", e.message);
    let e = handle_op("lora_rows", &json!({"chunks":[{}],"limit":"x"})).unwrap_err();
    assert!(e.message.contains("limit"), "{}", e.message);
    // Mistyped title was silently shadowed by custody_id.
    let e = handle_op(
        "lora_rows",
        &json!({"chunks":[{"chunk_id":"c1","text":"ENTITY"}],
  "source_ref":{"title":123,"custody_id":"ok"}}),
    )
    .unwrap_err();
    assert!(e.message.contains("title"), "{}", e.message);
}
#[test]
fn output_work_budgets83() {
    // Overlap blowup: 2001 chunks x ~20000 chars emitted from 40k input.
    let text = "a ".repeat(20_000);
    assert!(handle_op(
        "chunk",
        &json!({"text":text,"max_tokens":10000,"overlap_tokens":9995})
    )
    .is_err());
    // LoRA rows clone chunk text with no output budget when terms empty.
    let chunks: Vec<_> = (0..11)
        .map(|i| json!({"chunk_id":format!("c{i}"),"text":"x".repeat(1_000_000)}))
        .collect();
    assert!(handle_op("lora_rows", &json!({"chunks":chunks,"terms":[],"limit":11})).is_err());
}
#[test]
fn pinned_semantics_guard83() {
    let v = handle_op(
        "learning_vector",
        &json!({"chunks":[{"chunk_id":"c1","text":"ENTITY"}]}),
    )
    .unwrap();
    assert_eq!(v["chunk_count"], json!(1));
    let v = handle_op("chunk", &json!({"text":"","source_ref":null})).unwrap();
    assert_eq!(v["chunks"][0]["token_count"], json!(0));
    let v = handle_op(
        "lora_rows",
        &json!({"chunks":[{"chunk_id":"c1","text":"ENTITY"}],"limit":0}),
    )
    .unwrap();
    assert_eq!(v["rows"], json!([]));
}
