// Wave86: ref-string-sim 14 -> 20. Composition: 1 valid + 3 defect + 2 guard
// (crate was already hardened in wave54; only three real defect classes found,
// guards labelled, no defect invented).
use ref_string_sim::{handle_op, jaro, jaro_winkler, manifest, normalized_levenshtein};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    // Padded/control content is meaningful string content, not an identity.
    let v = handle_op("similarity", &json!({"a": " a\n", "b": "a"})).unwrap();
    assert!(v["jaro"].as_f64().unwrap() < 1.0);
    let v = handle_op("similarity", &json!({"a": "abc", "b": "abc"})).unwrap();
    assert_eq!(v["jaro_winkler"], json!(1.0));
    assert_eq!(v["normalized_levenshtein"], json!(1.0));
}

#[test]
fn defect_manifest_schema_closed_and_typed() {
    let m = serde_json::to_value(manifest()).unwrap();
    let contracts = m["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 1);
    let s = &contracts[0]["input_schema"];
    assert_eq!(s["additionalProperties"], json!(false), "{s}");
    assert_eq!(s["required"], json!(["a", "b"]));
    assert_eq!(s["properties"]["a"]["type"], json!("string"));
    assert_eq!(s["properties"]["b"]["type"], json!("string"));
    assert_eq!(s["properties"]["a"]["maxLength"], json!(4096));
    assert_eq!(s["properties"]["b"]["maxLength"], json!(4096));
}

#[test]
fn defect_unknown_field_error_echo_bounded() {
    let huge = "x".repeat(100_000);
    let mut obj = serde_json::Map::new();
    obj.insert("a".into(), json!("x"));
    obj.insert("b".into(), json!("y"));
    obj.insert(huge, json!(1));
    let e = handle_op("similarity", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(e.message.len() < 300, "echoed {} chars", e.message.len());
}

#[test]
fn defect_unknown_op_error_echo_bounded() {
    let e = handle_op(&"x".repeat(100_000), &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(e.message.len() < 300, "echoed {} chars", e.message.len());
}

#[test]
fn guard_symmetry_range_property() {
    // Deterministic pseudo-random pairs: symmetry + [0,1] range for all three.
    let mut state = 0x2545F491u32;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    for _ in 0..200 {
        let mk = |next: &mut dyn FnMut() -> u32| -> String {
            let len = (next() % 12) as usize;
            (0..len)
                .map(|_| (b'a' + (next() % 6) as u8) as char)
                .collect()
        };
        let a = mk(&mut next);
        let b = mk(&mut next);
        for f in [jaro, jaro_winkler, normalized_levenshtein] {
            let (x, y) = (f(&a, &b), f(&b, &a));
            assert!((x - y).abs() < 1e-12, "{a} {b} {x} {y}");
            assert!((0.0..=1.0).contains(&x), "{a} {b} {x}");
        }
        assert_eq!(jaro(&a, &a), 1.0);
    }
}

#[test]
fn guard_cap_boundary_and_disjoint() {
    let ok = "a".repeat(4096);
    assert!(handle_op("similarity", &json!({"a": ok, "b": "a"})).is_ok());
    let big = "a".repeat(4097);
    assert!(handle_op("similarity", &json!({"a": "a", "b": big})).is_err());
    let v = handle_op("similarity", &json!({"a": "aaa", "b": "zzz"})).unwrap();
    assert_eq!(v["jaro"], json!(0.0));
    assert_eq!(v["normalized_levenshtein"], json!(0.0));
}
