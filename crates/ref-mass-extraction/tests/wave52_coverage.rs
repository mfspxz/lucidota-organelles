use ref_mass_extraction::handle_op;
use serde_json::json;
fn merge(patch: serde_json::Value) -> Result<serde_json::Value, impl std::fmt::Debug> {
    let mut v = json!({"records":[{"id":"r1","messages":[{"role":"user","content":"hi"}]}],
        "labels":[{"id":"r1"}],"source_file":"s","source_sha":"h","now":"t"});
    v.as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    handle_op("merge_labels", &v)
}
#[test]
fn valid_semantics_preserved() {
    // Positional label fallback, numeric record id, passthrough extras in
    // record/label (hash covers label), absent now.
    let out = handle_op(
        "merge_labels",
        &json!({"records":[{"id":7,"extra":1}],
        "labels":[{"id":"other","note":"x"}],"source_file":"s","source_sha":"h"}),
    )
    .unwrap();
    assert_eq!(out["pairs"][0]["id"], json!("7"));
    assert_eq!(out["pairs"][0]["created_at"], json!(""));
    assert_eq!(
        handle_op("extract_json", &json!({"text":"{\"a\":1}"})).unwrap()["object"],
        json!({"a":1})
    );
}
#[test]
fn unknown_fields_and_op_status() {
    assert!(handle_op("extract_json", &json!({"text":"{}","texxt":"x"})).is_err());
    assert!(handle_op("chunk_records", &json!({"records":[1],"chunk_szie":2})).is_err());
    assert!(merge(json!({"source_fiel":"s"})).is_err());
    assert!(handle_op("extract_json", &json!("{}")).is_err());
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn identity_and_passthrough_strictness() {
    for p in [
        json!({"source_file":" "}),
        json!({"source_file":" s "}),
        json!({"source_sha":" h"}),
        json!({"now":" "}),
        json!({"now":" t "}),
        json!({"labels":[{"id":"r1","content_type":" "}]}),
        json!({"labels":[{"id":"r1","content_type":" case"}]}),
        json!({"labels":[{"id":"r1","reasoning_patterns":["a"," a"]}]}),
        json!({"labels":[{"id":"r1","reasoning_patterns":["a","a"]}]}),
        json!({"labels":[{"id":"r1","reasoning_patterns":[" "]}]}),
        json!({"labels":[{"id":"r1","created_at":" "}]}),
        json!({"labels":[{"id":"r1","claim_codes":"A"}]}),
        json!({"labels":[{"id":"r1","outcome":7}]}),
        json!({"records":[{"id":"r1","claim_codes":[7]}]}),
        json!({"records":[{"id":"r1","outcome":" "}]}),
        json!({"records":[{"id":"r1","messages":[{"role":7,"content":"hi"}]}]}),
        json!({"records":[{"id":"r1","messages":[{"role":"user"}]}]}),
        json!({"records":[{"id":" r1 ","messages":[]}]}),
        // duplicate record ids, incl. numeric/string collision
        json!({"records":[{"id":"r1"},{"id":"r1"}]}),
        json!({"records":[{"id":1},{"id":"1"}]}),
    ] {
        assert!(merge(p.clone()).is_err(), "{p}");
    }
}
#[test]
fn present_fields_validated_even_when_unused() {
    // sections/full_text mistyped but messages present: was ignored.
    assert!(merge(
        json!({"records":[{"id":"r1","messages":[{"role":"user","content":"hi"}],"sections":7}]})
    )
    .is_err());
    assert!(merge(
        json!({"records":[{"id":"r1","messages":[{"role":"user","content":"hi"}],"full_text":7}]})
    )
    .is_err());
    assert!(
        merge(json!({"records":[{"id":"r1","full_text":"x","sections":{"issues":7}}]})).is_err()
    );
    // Empty full_text must not shadow a present text field.
    let out = merge(json!({"records":[{"id":"r1","full_text":"","text":"real"}]})).unwrap();
    assert_eq!(
        out["pairs"][0]["training_pair"]["messages"][1]["content"],
        json!("real")
    );
}
#[test]
fn caps_and_depth() {
    let big = "x".repeat(1_000_001);
    assert!(handle_op("extract_json", &json!({"text":big})).is_err());
    let recs: Vec<_> = (0..100_001).map(|i| json!(i)).collect();
    assert!(handle_op("chunk_records", &json!({"records":recs,"chunk_size":10})).is_err());
    let recs: Vec<_> = (0..100_001).map(|i| json!({"id":i})).collect();
    assert!(merge(json!({"records":recs})).is_err());
    // Deeply nested label: py_json recursion must not stack-overflow.
    let mut deep = json!(1);
    for _ in 0..500 {
        deep = json!([deep]);
    }
    assert!(merge(json!({"labels":[{"id":"r1","deep":deep}]})).is_err());
}
#[test]
fn neg_zero_quality_normalized() {
    let out = merge(json!({"labels":[{"id":"r1","quality_score":-0.0}]})).unwrap();
    let q = out["pairs"][0]["quality_score"].as_f64().unwrap();
    assert_eq!(q, 0.0);
    assert!(q.is_sign_positive());
}
