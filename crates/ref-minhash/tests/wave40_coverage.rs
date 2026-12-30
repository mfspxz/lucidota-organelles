use ref_minhash::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("signature", &json!({"tokens":["a"],"kk":4})).is_err());
    assert!(handle_op("signature", &json!({"tokens":"a b","widthh":2,"k":4})).is_err());
    // k is meaningless for shingles and was silently ignored
    assert!(handle_op("shingles", &json!({"text":"a b","width":2,"k":4})).is_err());
    assert!(handle_op("similarity", &json!({"a":["x"],"b":["x"],"kk":4})).is_err());
    for inp in [json!([]), json!("x"), json!(null)] {
        assert!(handle_op("signature", &inp).is_err(), "{inp}");
    }
}
#[test]
fn unknown_op_not_found_and_mixed_similarity_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    // sig mode silently ignored a/b token fields
    assert!(handle_op(
        "similarity",
        &json!({"sig_a":[1],"sig_b":[1],"a":["x"],"b":["x"]})
    )
    .is_err());
    assert!(handle_op("similarity", &json!({"sig_a":[1],"sig_b":[1],"k":4})).is_err());
    assert!(handle_op("similarity", &json!({"sig_a":[1],"sig_b":[1],"width":2})).is_err());
}
#[test]
fn caps_enforced() {
    let toks: Vec<_> = (0..100_001).map(|i| json!(format!("t{i}"))).collect();
    assert!(handle_op("signature", &json!({"tokens":toks,"k":4})).is_err());
    let sig: Vec<_> = vec![json!(1); 100_001];
    assert!(handle_op("similarity", &json!({"sig_a":sig.clone(),"sig_b":sig})).is_err());
    let big = "word ".repeat(200_001);
    assert!(handle_op("shingles", &json!({"text":big,"width":2})).is_err());
}
#[test]
fn blank_or_padded_tokens_rejected() {
    for toks in [json!([" "]), json!([" a"]), json!(["a "])] {
        assert!(handle_op("signature", &json!({"tokens":toks,"k":4})).is_err());
    }
    // empty tokens are established valid input, filtered out
    let o = handle_op("signature", &json!({"tokens":["a","a",""],"k":4})).unwrap();
    assert_eq!(o["n_tokens"], json!(1));
    // shingle tokens containing internal spaces (string mode) stay valid
    let o = handle_op("signature", &json!({"tokens":"a b c","width":2,"k":4})).unwrap();
    assert_eq!(o["n_tokens"], json!(2));
}
#[test]
fn signature_work_cap() {
    // k * distinct tokens hashing work must be bounded
    let toks: Vec<_> = (0..1001).map(|i| json!(format!("t{i}"))).collect();
    assert!(handle_op("signature", &json!({"tokens":toks,"k":10000})).is_err());
}
#[test]
fn n_tokens_counts_distinct_nonempty() {
    let o = handle_op("signature", &json!({"tokens":["a","a","b"],"k":4})).unwrap();
    assert_eq!(o["n_tokens"], json!(2));
    let o = handle_op("signature", &json!({"tokens":[],"k":4})).unwrap();
    assert_eq!(o["n_tokens"], json!(0));
    assert_eq!(
        o["signature"],
        json!([u64::MAX, u64::MAX, u64::MAX, u64::MAX])
    );
}
