use ref_minhash::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_signature_similarity_shingles() {
    let o = handle_op("signature", &json!({"tokens":["a","b"],"k":4})).unwrap();
    assert_eq!(o["k"], json!(4));
    assert_eq!(o["n_tokens"], json!(2));
    assert_eq!(o["signature"].as_array().unwrap().len(), 4);
    let s = handle_op("similarity", &json!({"sig_a":[1,2],"sig_b":[1,3]})).unwrap();
    assert_eq!(s["similarity"], json!(0.5));
    let sh = handle_op("shingles", &json!({"text":"a b c","width":2})).unwrap();
    assert_eq!(sh["shingles"], json!(["a b", "b c"]));
}
#[test]
fn defect_manifest_schemas_closed() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{}",
            c["op"]
        );
        assert!(c["input_schema"]["properties"].is_object(), "{}", c["op"]);
    }
    let sig = &m["contracts"][0]["input_schema"]["properties"];
    assert!(sig.get("width").is_some() && sig.get("k").is_some());
    let sim = &m["contracts"][1]["input_schema"]["properties"];
    assert!(sim.get("sig_a").is_some() && sim.get("a").is_some());
}
#[test]
fn defect_mistyped_width_not_ignored_or_masked() {
    assert!(handle_op("signature", &json!({"tokens":["a"],"width":"x"})).is_err());
    assert!(handle_op("similarity", &json!({"a":["x"],"b":["x"],"width":"x"})).is_err());
    let e = handle_op("shingles", &json!({"width":"x"})).unwrap_err();
    assert!(e.message.contains("width"), "{}", e.message);
    let e = handle_op("signature", &json!({"width":"x"})).unwrap_err();
    assert!(e.message.contains("width"), "{}", e.message);
}
#[test]
fn defect_token_identity_bounded() {
    assert!(handle_op("signature", &json!({"tokens":["a b"]})).is_err());
    assert!(handle_op("signature", &json!({"tokens":["a\nb"]})).is_err());
    assert!(handle_op("signature", &json!({"tokens":["a".repeat(4097)]})).is_err());
}
#[test]
fn defect_caps_checked_from_shape_before_clone() {
    let sig: Vec<_> = vec![json!(1); 100_001];
    let e = handle_op("similarity", &json!({"sig_a":sig,"sig_b":["x"]})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
    let mut toks: Vec<_> = (0..100_000).map(|i| json!(format!("t{i}"))).collect();
    toks.push(json!(7));
    let e = handle_op("signature", &json!({"tokens":toks})).unwrap_err();
    assert!(e.message.contains("cap"), "{}", e.message);
}
#[test]
fn guard_empty_and_duplicate_tokens() {
    let o = handle_op("signature", &json!({"tokens":[],"k":2})).unwrap();
    assert_eq!(o["signature"], json!([u64::MAX, u64::MAX]));
    assert_eq!(o["n_tokens"], json!(0));
    let o = handle_op("signature", &json!({"tokens":["a","a",""],"k":2})).unwrap();
    assert_eq!(o["n_tokens"], json!(1));
    let sh = handle_op("shingles", &json!({"text":"a b","width":5})).unwrap();
    assert_eq!(sh["shingles"], json!(["a b"]));
}
