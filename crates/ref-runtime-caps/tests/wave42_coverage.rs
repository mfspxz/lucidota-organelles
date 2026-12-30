use ref_runtime_caps::handle_op;
use serde_json::{json, Value};

#[test]
fn unknown_fields_and_op_rejected() {
    assert!(handle_op("constants", &json!({"bogus": 1})).is_err());
    // Typo'd limit silently fell back to 20000.
    assert!(handle_op("cap_text", &json!({"s": "hello", "limitt": 2})).is_err());
    assert!(handle_op(
        "clamp_int",
        &json!({"name": "x", "x": 1, "lo": 0, "hi": 2, "limit": 1})
    )
    .is_err());
    assert!(handle_op("bounded_payload", &json!({"payload": {}, "max_char": 1})).is_err());
    assert!(handle_op("array_budget", &json!({"sizes": [1], "max_elem": 1})).is_err());
    assert!(handle_op("constants", &json!([])).is_err());
    assert!(handle_op("cap_text", &json!("x")).is_err());
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn clamp_name_identity() {
    for name in [" x", "x ", " ", ""] {
        assert!(
            handle_op(
                "clamp_int",
                &json!({"name": name, "x": 1, "lo": 0, "hi": 2})
            )
            .is_err(),
            "{name:?}"
        );
    }
    let ok = handle_op(
        "clamp_int",
        &json!({"name": "max_dim", "x": 2, "lo": 0, "hi": 2}),
    )
    .unwrap();
    assert_eq!(ok["value"], json!(2));
}

#[test]
fn cap_text_input_cap() {
    let huge = "a".repeat(1_000_001);
    assert!(handle_op("cap_text", &json!({"s": huge})).is_err());
    // Truncation semantics preserved below the cap.
    let out = handle_op("cap_text", &json!({"s": "hello", "limit": 2})).unwrap();
    assert_eq!(out["text"], json!("he"));
    assert_eq!(out["truncated"], json!(true));
    let out = handle_op("cap_text", &json!({"s": null})).unwrap();
    assert_eq!(out["text"], json!(""));
    assert_eq!(out["truncated"], json!(false));
}

#[test]
fn bounded_payload_depth_and_size_caps() {
    // Unbounded recursion in the Python-JSON renderer.
    let mut deep = json!(1);
    for _ in 0..500 {
        deep = Value::Array(vec![deep]);
    }
    assert!(handle_op("bounded_payload", &json!({"payload": deep})).is_err());
    let wide: Vec<_> = (0..100_001).map(|i| json!(i)).collect();
    assert!(handle_op("bounded_payload", &json!({"payload": wide})).is_err());
    let huge = "a".repeat(1_000_001);
    assert!(handle_op("bounded_payload", &json!({"payload": {"s": huge}})).is_err());
    // Moderate nesting still renders, sorted keys, capped output.
    let out = handle_op("bounded_payload", &json!({"payload": {"b": [1, {"a": 2}]}})).unwrap();
    assert_eq!(out["text"], json!("{\"b\": [1, {\"a\": 2}]}"));
    assert_eq!(out["truncated"], json!(false));
}

#[test]
fn array_budget_caps() {
    let many = vec![1i64; 100_001];
    assert!(handle_op(
        "array_budget",
        &json!({"sizes": many, "max_elems": 2_000_000})
    )
    .is_err());
    // Exact boundary preserved; overshoot still rejected.
    let ok = handle_op("array_budget", &json!({"sizes": [3, 4], "max_elems": 7})).unwrap();
    assert_eq!(ok["total"], json!(7));
    assert!(handle_op("array_budget", &json!({"sizes": [3, 4], "max_elems": 6})).is_err());
}

#[test]
fn valid_semantics_preserved() {
    let out = handle_op("constants", &json!({})).unwrap();
    assert_eq!(out["MAX_TEXT_CHARS"], json!(20000));
    assert_eq!(out["MAX_ARRAY_ELEMS"], json!(2000000));
    for falsy in [json!(null), json!({}), json!([]), json!(false), json!("")] {
        let out = handle_op("bounded_payload", &json!({"payload": falsy})).unwrap();
        assert_eq!(out["text"], json!("{}"));
    }
    let out = handle_op(
        "bounded_payload",
        &json!({"payload": {"a": "hello world"}, "max_chars": 5}),
    )
    .unwrap();
    assert_eq!(out["truncated"], json!(true));
    assert_eq!(out["text"].as_str().unwrap().chars().count(), 5);
}
