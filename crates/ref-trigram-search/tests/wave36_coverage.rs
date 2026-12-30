use ref_trigram_search::{handle_op, search, trigrams_op};
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "search",
        &json!({"documents":[{"id":"a","text":"hello"}],"query":"hell","limit":1})
    )
    .is_err());
    assert!(handle_op(
        "search",
        &json!({"documents":[{"id":"a","text":"hello","score":1}],"query":"hell"})
    )
    .is_err());
    assert!(handle_op("trigrams", &json!({"text":"hello","lower":true})).is_err());
    assert!(handle_op("search", &json!([1])).is_err());
}
#[test]
fn unknown_op_not_found() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
}
#[test]
fn inputs_capped() {
    let docs: Vec<(String, String)> = (0..100_001).map(|i| (i.to_string(), "x".into())).collect();
    assert!(search(&docs, "x").is_err());
    assert!(trigrams_op(&"x".repeat(1_000_001)).is_err());
    let big = vec![("a".to_string(), "x".repeat(10_000_001))];
    assert!(search(&big, "xxx").is_err());
    let docs = vec![("a".to_string(), "hello".to_string())];
    assert!(search(&docs, &"x".repeat(100_001)).is_err());
}
#[test]
fn overlapping_positions_exact() {
    let docs = vec![("a".into(), "ababab".into())];
    let out = search(&docs, "aba").unwrap();
    assert_eq!(out["matches"][0]["positions"], json!([0, 2]));
    assert_eq!(out["matches"][0]["occurrences"], json!(2));
    let docs = vec![("a".into(), "aaaa".into())];
    let out = search(&docs, "aa").unwrap();
    assert_eq!(out["method"], json!("full-scan-short-query"));
    assert_eq!(out["matches"][0]["positions"], json!([0, 1, 2]));
}
#[test]
fn unicode_case_insensitive_exact() {
    let docs = vec![("a".into(), "HÉLLO".into()), ("b".into(), "bye".into())];
    let out = search(&docs, "hél").unwrap();
    assert_eq!(out["matched_docs"], json!(1));
    assert_eq!(out["matches"][0]["positions"], json!([0]));
}
#[test]
fn empty_text_doc_and_index_count() {
    let docs = vec![("a".into(), "".into()), ("b".into(), "abcd".into())];
    let out = search(&docs, "abc").unwrap();
    assert_eq!(out["matched_docs"], json!(1));
    assert_eq!(out["index_trigrams"], json!(2));
    assert_eq!(out["candidates_examined"], json!(1));
}
