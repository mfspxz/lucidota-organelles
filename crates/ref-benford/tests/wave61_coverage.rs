//! Wave61 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_benford::{analyze, handle_op, manifest};
use serde_json::json;

#[test]
fn valid_analyze_and_expected_preserved() {
    let o = analyze(&[10.0, 20.0, 30.0]).unwrap();
    assert_eq!(o["sample_size"], 3);
    assert_eq!(o["digits"][0]["count"], 1);
    let e = handle_op("expected", &json!({})).unwrap();
    let sum: f64 = e["distribution"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["probability"].as_f64().unwrap())
        .sum();
    assert!((sum - 1.0).abs() < 1e-12);
    let o = handle_op("analyze", &json!({"numbers":[1,2,3]})).unwrap();
    assert_eq!(o["sample_size"], 3);
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("analyze", &json!({"numbers":[1,2],"number":[3]})).is_err());
    assert!(handle_op("expected", &json!({"numbers":[1]})).is_err());
    assert!(handle_op("expected", &json!({"extra":true})).is_err());
}

#[test]
fn schemas_closed() {
    for c in &manifest().contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert_eq!(c.input_schema["type"], json!("object"), "{}", c.op);
    }
    let analyze_schema = &manifest().contracts[0].input_schema;
    assert_eq!(analyze_schema["required"], json!(["numbers"]));
}

#[test]
fn unknown_op_is_not_found_before_input_shape() {
    let e = handle_op("bogus", &json!([1, 2])).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found", "{e}");
    // known ops still reject non-object input as rejected
    let e = handle_op("analyze", &json!([1, 2])).unwrap_err();
    assert_eq!(e.code, "rejected", "{e}");
}

#[test]
fn count_cap_checked_before_element_conversion() {
    // 100001 elements with a mistyped tail: the cap must fire before
    // converting every element (before wave61 the whole array was
    // converted first and the mistype error masked the cap)
    let mut nums: Vec<serde_json::Value> = vec![json!(1); 100_001];
    nums[100_000] = json!("x");
    let e = handle_op("analyze", &json!({"numbers": nums})).unwrap_err();
    assert!(e.message.contains("100000"), "{e}");
}

#[test]
fn large_integers_not_rounded_through_f64() {
    // 9999999999999999 as f64 is 1e16 (digit 1); true first digit is 9.
    // 8999999999999999 as f64 rounds to 9e15 (digit 9); true digit is 8.
    let o = handle_op(
        "analyze",
        &json!({"numbers":[9999999999999999u64, 8999999999999999u64, -9999999999999999i64]}),
    )
    .unwrap();
    assert_eq!(o["digits"][8]["count"], 2, "{o}");
    assert_eq!(o["digits"][7]["count"], 1, "{o}");
    assert_eq!(o["digits"][0]["count"], 0, "{o}");
}
