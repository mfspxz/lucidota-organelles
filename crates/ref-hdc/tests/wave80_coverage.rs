use ref_hdc::{bundle, handle_op, hdc_similarity, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved80() {
    // Absent shifts defaults to 1; empty permute pinned.
    let v = handle_op("permute", &json!({"vector":[1,-1,1]})).unwrap();
    assert_eq!(v["vector"], json!([1, 1, -1]));
    assert_eq!(ref_hdc::permute(&[], 3), Vec::<i64>::new());
    // Genuine bind overflow still rejected (direct API).
    assert!(ref_hdc::bind(&[i64::MIN], &[-1]).is_err());
}
#[test]
fn manifest_schemas_closed80() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "random_vector" => &["seed", "dim"],
            "symbol_vector" => &["symbol", "dim"],
            "bind" | "similarity" => &["a", "b"],
            "bundle" => &["vectors"],
            "permute" => &["vector", "shifts"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
    }
}
#[test]
fn echo_and_shape_cap_before_convert80() {
    let mut i = json!({"a":[1],"b":[1]});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("bind", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    // Bundle work cap checked only after converting every vector, so a
    // mistyped entry masked the work-cap rejection.
    let mut vecs: Vec<serde_json::Value> = (0..101).map(|_| json!(vec![1i64; 100_000])).collect();
    vecs.push(json!(["x"]));
    let e = handle_op("bundle", &json!({"vectors":vecs})).unwrap_err();
    assert!(e.message.contains("work exceeds"), "{}", e.message);
}
#[test]
fn symbol_identity80() {
    // Symbol identity up to 1M chars with controls, echoed unbounded.
    assert!(handle_op("symbol_vector", &json!({"symbol":"s".repeat(5000),"dim":4})).is_err());
    assert!(handle_op("symbol_vector", &json!({"symbol":"a\u{1}b","dim":4})).is_err());
}
#[test]
fn direct_overflow_fallback80() {
    // i64 sum overflowed although similarity/bundle sign are finite.
    let s = hdc_similarity(&[i64::MAX, i64::MAX], &[1, 1]).unwrap();
    assert!((s / i64::MAX as f64 - 1.0).abs() < 1e-12);
    assert_eq!(bundle(&[vec![i64::MAX], vec![i64::MAX]]).unwrap(), vec![1]);
    assert_eq!(bundle(&[vec![i64::MIN], vec![i64::MIN]]).unwrap(), vec![-1]);
}
#[test]
fn guard_property80() {
    let a = vec![1i64, -1, 1, -1];
    assert_eq!(hdc_similarity(&a, &a).unwrap(), 1.0);
    assert_eq!(ref_hdc::bind(&a, &a).unwrap(), vec![1, 1, 1, 1]);
}
