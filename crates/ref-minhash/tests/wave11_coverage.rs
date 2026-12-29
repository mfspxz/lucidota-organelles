use ref_minhash::handle_op;
use serde_json::json;
#[test]
fn signature_exact_blake2b() {
    let o = handle_op("signature", &json!({"tokens":["a"],"k":2})).unwrap();
    assert_eq!(
        o["signature"],
        json!([10258208812778121083u64, 5592101369857394300u64])
    );
    assert_eq!(o["n_tokens"], json!(1));
    let dup = handle_op("signature", &json!({"tokens":["a","a",""],"k":2})).unwrap();
    assert_eq!(dup["signature"], o["signature"]);
}
#[test]
fn empty_signature_max() {
    let o = handle_op("signature", &json!({"tokens":[],"k":2})).unwrap();
    assert_eq!(o["signature"], json!([u64::MAX, u64::MAX]));
}
#[test]
fn similarity_exact() {
    let o = handle_op("similarity", &json!({"sig_a":[1,2,3],"sig_b":[1,9,3]})).unwrap();
    assert!((o["similarity"].as_f64().unwrap() - 2.0 / 3.0).abs() < 1e-12);
    let o = handle_op("similarity", &json!({"a":["x","y"],"b":["y","x"],"k":16})).unwrap();
    assert_eq!(o["similarity"], json!(1.0));
}
#[test]
fn shingles_exact() {
    let o = handle_op("shingles", &json!({"text":"a b c d","width":2})).unwrap();
    assert_eq!(o["shingles"], json!(["a b", "b c", "c d"]));
    let o = handle_op("shingles", &json!({"text":"a b","width":5})).unwrap();
    assert_eq!(o["shingles"], json!(["a b"]));
    let o = handle_op("shingles", &json!({"text":"","width":2})).unwrap();
    assert_eq!(o["shingles"], json!([]));
    let o = handle_op("signature", &json!({"tokens":"a b c","width":2,"k":4})).unwrap();
    assert_eq!(o["n_tokens"], json!(2));
}
#[test]
fn k_and_width_malformed_rejected() {
    for k in [json!(0), json!(-1), json!(2.5), json!("8"), json!(100001)] {
        assert!(handle_op("signature", &json!({"tokens":["a"],"k":k})).is_err());
    }
    for w in [json!(0), json!(-1), json!(2.5), json!("2")] {
        assert!(handle_op("shingles", &json!({"text":"a b","width":w})).is_err());
        assert!(handle_op("signature", &json!({"tokens":"a b","width":w,"k":4})).is_err());
    }
}
#[test]
fn similarity_malformed_rejected() {
    assert!(handle_op("similarity", &json!({"sig_a":[1,2]})).is_err());
    assert!(handle_op("similarity", &json!({"sig_a":[1],"sig_b":[1,2]})).is_err());
    assert!(handle_op("similarity", &json!({"sig_a":[],"sig_b":[]})).is_err());
    assert!(handle_op("similarity", &json!({"sig_a":[-1],"sig_b":[1]})).is_err());
    assert!(handle_op("similarity", &json!({"sig_a":[1.5],"sig_b":[1]})).is_err());
    assert!(handle_op("similarity", &json!({"a":["x"]})).is_err());
    assert!(handle_op("signature", &json!({"tokens":[1],"k":4})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
