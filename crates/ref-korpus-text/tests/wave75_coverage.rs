use ref_korpus_text::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved75() {
    let o = handle_op("minhash", &json!({"text":"a b c d e f"})).unwrap();
    assert_eq!(o["signature"].as_array().unwrap().len(), 64);
    assert_eq!(o["shingle_count"], json!(2));
    let o = handle_op("minhash", &json!({"text":"","k":2})).unwrap();
    assert_eq!(
        o["signature"],
        json!([u64::MAX.to_string(), u64::MAX.to_string()])
    );
    assert_eq!(
        handle_op("entropy", &json!({"text":""})).unwrap()["entropy"],
        json!(0.0)
    );
    assert_eq!(
        handle_op("entropy", &json!({"text":"ab"})).unwrap()["entropy"],
        json!(1.0)
    );
    let o = handle_op("vector_literal", &json!({"values":[32767,-32767,0,-0.0]})).unwrap();
    assert_eq!(
        o["vector_literal"],
        json!("[1.00000000,-1.00000000,0.00000000,0.00000000]")
    );
}
#[test]
fn manifest_schemas_closed75() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("minhash", vec!["text", "k"]),
        ("entropy", vec!["text"]),
        ("vector_literal", vec!["values", "int16_max"]),
    ];
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let (_, keys) = want
            .iter()
            .find(|(op, _)| *op == c["op"].as_str().unwrap())
            .unwrap();
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn exact_and_optional_first75() {
    assert!(handle_op("vector_literal", &json!({"values":[9007199254740993u64]})).is_err());
    assert!(handle_op(
        "vector_literal",
        &json!({"values":[1],"int16_max":9007199254740993u64})
    )
    .is_err());
    let e = handle_op("minhash", &json!({"k":"x"})).unwrap_err();
    assert!(e.message.contains("k must"), "{}", e.message);
    let e = handle_op("vector_literal", &json!({"int16_max":"x"})).unwrap_err();
    assert!(e.message.contains("int16_max"), "{}", e.message);
}
#[test]
fn vector_budget_and_shape_cap75() {
    // each formatted value ~317 chars; 10000 of them is a >3M-char literal
    let vals = vec![json!(1e308); 10000];
    assert!(handle_op("vector_literal", &json!({"values":vals,"int16_max":1})).is_err());
    // shape cap decided before element conversion: mistyped tail must not mask it
    let mut vals = vec![json!(1); 100001];
    vals.push(json!("bad"));
    let e = handle_op("vector_literal", &json!({"values":vals})).unwrap_err();
    assert!(e.message.contains("100000"), "{}", e.message);
}
#[test]
fn echo_bounds75() {
    let mut inp = json!({"text":"hi"});
    inp["z".repeat(5000)] = json!(1);
    let e = handle_op("entropy", &inp).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(&"z".repeat(5000), &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn guard_property75() {
    let a = handle_op(
        "minhash",
        &json!({"text":"One  Two three four five six","k":8}),
    )
    .unwrap();
    let b = handle_op(
        "minhash",
        &json!({"text":"one two three four five six","k":8}),
    )
    .unwrap();
    assert_eq!(a, b);
    for t in ["aaaa", "abcd", "aabbc", "xyzxyz"] {
        let e = handle_op("entropy", &json!({"text":t})).unwrap()["entropy"]
            .as_f64()
            .unwrap();
        assert!((0.0..=2.0).contains(&e), "{t} {e}");
    }
}
