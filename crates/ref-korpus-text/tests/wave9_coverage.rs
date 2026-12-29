use ref_korpus_text::handle_op;
use serde_json::json;
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}
#[test]
fn entropy_exact() {
    close(
        handle_op("entropy", &json!({"text":"ab"})).unwrap()["entropy"]
            .as_f64()
            .unwrap(),
        1.0,
    );
    close(
        handle_op("entropy", &json!({"text":"aaaa"})).unwrap()["entropy"]
            .as_f64()
            .unwrap(),
        0.0,
    );
    close(
        handle_op("entropy", &json!({"text":"aab"})).unwrap()["entropy"]
            .as_f64()
            .unwrap(),
        0.9182958340544896,
    );
    close(
        handle_op("entropy", &json!({"text":""})).unwrap()["entropy"]
            .as_f64()
            .unwrap(),
        0.0,
    );
}
#[test]
fn minhash_short_exact_vs_blake2b() {
    let v = handle_op("minhash", &json!({"text":"  Hello   World ","k":4})).unwrap();
    assert_eq!(v["shingle_count"], json!(1));
    assert_eq!(
        v["signature"],
        json!([
            "11999029948132018879",
            "5302392059341556093",
            "10631473075255886514",
            "12888980971420870818"
        ])
    );
}
#[test]
fn minhash_shingles_and_empty_exact() {
    let v = handle_op(
        "minhash",
        &json!({"text":"one two three four five six","k":4}),
    )
    .unwrap();
    assert_eq!(v["shingle_count"], json!(2));
    assert_eq!(
        v["signature"],
        json!([
            "10084723231313887944",
            "2821993993155657246",
            "1647545212545330517",
            "1692787216950210425"
        ])
    );
    let v = handle_op("minhash", &json!({"text":"   ","k":3})).unwrap();
    assert_eq!(v["shingle_count"], json!(0));
    assert_eq!(
        v["signature"],
        json!([
            "18446744073709551615",
            "18446744073709551615",
            "18446744073709551615"
        ])
    );
}
#[test]
fn vector_literal_exact() {
    let v = handle_op("vector_literal", &json!({"values":[32767,0,-32767]})).unwrap();
    assert_eq!(
        v["vector_literal"],
        json!("[1.00000000,0.00000000,-1.00000000]")
    );
    let v = handle_op("vector_literal", &json!({"values":[1],"int16_max":4})).unwrap();
    assert_eq!(v["vector_literal"], json!("[0.25000000]"));
}
#[test]
fn defect_k_rejected() {
    assert!(handle_op("minhash", &json!({"text":"a b","k":0})).is_err());
    assert!(handle_op("minhash", &json!({"text":"a b","k":-1})).is_err());
    assert!(handle_op("minhash", &json!({"text":"a b","k":1.5})).is_err());
    assert!(handle_op("minhash", &json!({"text":"a b","k":100000000})).is_err());
}
#[test]
fn defect_int16_max_rejected() {
    assert!(handle_op("vector_literal", &json!({"values":[1],"int16_max":0})).is_err());
    assert!(handle_op("vector_literal", &json!({"values":[1],"int16_max":-4})).is_err());
}
