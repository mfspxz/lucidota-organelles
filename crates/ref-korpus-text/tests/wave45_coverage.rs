use ref_korpus_text::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // absent k defaults 64, absent int16_max defaults 32767
    let o = handle_op("minhash", &json!({"text":"a b c d e f"})).unwrap();
    assert_eq!(o["signature"].as_array().unwrap().len(), 64);
    assert_eq!(o["shingle_count"], json!(2));
    let o = handle_op("entropy", &json!({"text":"ab"})).unwrap();
    assert!((o["entropy"].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let o = handle_op("vector_literal", &json!({"values":[32767]})).unwrap();
    assert_eq!(o["vector_literal"], json!("[1.00000000]"));
    // empty text minhash = MAX signature, preserved
    let o = handle_op("minhash", &json!({"text":"","k":2})).unwrap();
    assert_eq!(o["shingle_count"], json!(0));
}
#[test]
fn unknown_fields_rejected() {
    // typo'd k silently fell back to 64
    assert!(handle_op("minhash", &json!({"text":"a b c d e","kk":8})).is_err());
    assert!(handle_op("entropy", &json!({"text":"ab","zz":1})).is_err());
    assert!(handle_op("vector_literal", &json!({"values":[1],"int16max":2})).is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("entropy", &json!([])).is_err());
    assert!(handle_op("minhash", &json!("text")).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let huge = "word ".repeat(200_001); // >1M chars
    assert!(handle_op("minhash", &json!({"text":huge})).is_err());
    let huge = "x".repeat(1_000_001);
    assert!(handle_op("entropy", &json!({"text":huge})).is_err());
    let big: Vec<f64> = vec![1.0; 100_001];
    assert!(handle_op("vector_literal", &json!({"values":big})).is_err());
    // minhash work cap: k * shingles hash evaluations
    let text = (0..2_600)
        .map(|i| format!("w{i}"))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(handle_op("minhash", &json!({"text":text,"k":4096})).is_err());
}
#[test]
fn mistyped_optionals_rejected() {
    assert!(handle_op("minhash", &json!({"text":"a b c d e","k":null})).is_err());
    assert!(handle_op("minhash", &json!({"text":"a b c d e","k":2.5})).is_err());
    assert!(handle_op("vector_literal", &json!({"values":[1],"int16_max":null})).is_err());
    assert!(handle_op("entropy", &json!({"text":7})).is_err());
}
#[test]
fn numeric_edges() {
    // quotient overflow formatted as "inf" inside the literal before
    assert!(handle_op(
        "vector_literal",
        &json!({"values":[1e308],"int16_max":1e-308})
    )
    .is_err());
    // -0.0 formatted as -0.00000000 before
    let o = handle_op("vector_literal", &json!({"values":[-0.0]})).unwrap();
    assert_eq!(o["vector_literal"], json!("[0.00000000]"));
    // single-char entropy is +0.0
    let o = handle_op("entropy", &json!({"text":"aaaa"})).unwrap();
    assert!(o["entropy"].as_f64().unwrap().is_sign_positive());
}
