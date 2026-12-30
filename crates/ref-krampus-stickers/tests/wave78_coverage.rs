use ref_krampus_stickers::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved78() {
    // Absent component_kind, entropy first-10000 contract, score clamp.
    let out = handle_op("river_label", &json!({"features": {}})).unwrap();
    assert_eq!(out["label"], "archive_component");
    let out = handle_op("normalize", &json!({"text": "  a  b "})).unwrap();
    assert_eq!(out["normalized"], json!("a b"));
    let out = handle_op(
        "sticker_score",
        &json!({"value": 1e308, "full_scale": 1e-308}),
    )
    .unwrap();
    assert_eq!(out["score"], 10000);
    let out = handle_op("links", &json!({"text": "[a](https://x.com) [[Page|p]]"})).unwrap();
    assert_eq!(out["links"].as_array().unwrap().len(), 2);
}
#[test]
fn manifest_schemas_closed78() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        ("normalize", vec!["text"]),
        ("entropy", vec!["text"]),
        ("links", vec!["text"]),
        ("sticker_score", vec!["value", "full_scale"]),
        ("river_label", vec!["features", "component_kind"]),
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
fn exact_integer_and_echo78() {
    // Integers beyond 2^53 rounded through as_f64.
    let big = 9007199254740993u64;
    assert!(handle_op("sticker_score", &json!({"value": big, "full_scale": big})).is_err());
    assert!(handle_op("river_label", &json!({"features": {"goal_signal": big}})).is_err());
    let mut i = json!({"text": "a"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("normalize", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    let mut f = serde_json::Map::new();
    f.insert("z".repeat(5000), json!(1));
    assert!(
        handle_op("river_label", &json!({"features": f}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn kind_identity78() {
    // component_kind identity unbounded / control characters accepted.
    assert!(handle_op(
        "river_label",
        &json!({"features": {}, "component_kind": "x".repeat(4097)})
    )
    .is_err());
    assert!(handle_op(
        "river_label",
        &json!({"features": {}, "component_kind": "py\u{1}thon_function"})
    )
    .is_err());
    // Empty kind preserved.
    let out = handle_op(
        "river_label",
        &json!({"features": {}, "component_kind": ""}),
    )
    .unwrap();
    assert_eq!(out["label"], "archive_component");
}
#[test]
fn optional_first78() {
    // Mistyped/padded component_kind masked by malformed features.
    let e = handle_op(
        "river_label",
        &json!({"features": "x", "component_kind": 7}),
    )
    .unwrap_err();
    assert!(e.message.contains("component_kind"), "{}", e.message);
    let e = handle_op(
        "river_label",
        &json!({"features": {"goal_signal": "x"}, "component_kind": " python_function"}),
    )
    .unwrap_err();
    assert!(e.message.contains("component_kind"), "{}", e.message);
}
#[test]
fn guard_property78() {
    // Entropy in [0, log2(distinct)]; score monotone and clamped.
    let out = handle_op("entropy", &json!({"text": "abcd"})).unwrap();
    let h = out["entropy"].as_f64().unwrap();
    assert!((0.0..=2.0).contains(&h));
    let s = |v: f64| {
        handle_op("sticker_score", &json!({"value": v, "full_scale": 4})).unwrap()["score"]
            .as_i64()
            .unwrap()
    };
    assert!(s(-1.0) == 0 && s(1.0) < s(2.0) && s(99.0) == 10000);
}
