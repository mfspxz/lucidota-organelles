// Wave87: 14->20. 1 valid + 5 defect.
use ref_hard_truth::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    assert_eq!(
        handle_op("words", &json!({"text":"The quick, brown!"})).unwrap()["words"],
        json!(["the", "quick", "brown"])
    );
    let v = json!({"pronoun":0.1});
    assert!(
        (handle_op("lsm_score", &json!({"a":v,"b":v})).unwrap()["score"]
            .as_f64()
            .unwrap()
            - 1.0)
            .abs()
            < 1e-9
    );
    assert_eq!(
        handle_op("persona_label", &json!({"text":"operator operator"})).unwrap()["label"],
        json!("operator")
    );
}
#[test]
fn defect_manifest_schemas_closed_optionals_and_echo() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{} {s}", c["op"]);
    }
    let by_op = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert_eq!(
        by_op("stylometry")["properties"]["dim"]["type"],
        json!("integer")
    );
    assert_eq!(
        by_op("train_hinge")["properties"]["epochs"]["type"],
        json!("integer")
    );
    assert_eq!(
        by_op("words")["properties"]["text"]["maxLength"],
        json!(100000)
    );
    assert_eq!(
        by_op("softmax")["properties"]["scores"]["maxItems"],
        json!(100000)
    );
    let huge = "x".repeat(100_000);
    let mut obj = serde_json::Map::new();
    obj.insert("text".into(), json!("hi"));
    obj.insert(huge.clone(), json!(1));
    let e = handle_op("words", &serde_json::Value::Object(obj)).unwrap_err();
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
    let e = handle_op(&huge, &json!({})).unwrap_err();
    assert!(e.message.len() < 300, "echoed {}", e.message.len());
}
#[test]
fn defect_lsm_score_scale_blind_epsilon() {
    // 0 vs 1e-9 is maximally different at that scale; 1e-6 epsilon scores ~1.
    let r = handle_op(
        "lsm_score",
        &json!({"a":{"pronoun":0.0},"b":{"pronoun":1e-9}}),
    )
    .unwrap();
    assert!(r["score"].as_f64().unwrap() < 0.01, "{r}");
    let r = handle_op(
        "lsm_score",
        &json!({"a":{"pronoun":0.0},"b":{"pronoun":0.0}}),
    )
    .unwrap();
    assert!((r["score"].as_f64().unwrap() - 1.0).abs() < 1e-9, "{r}");
}
#[test]
fn defect_softmax_exact_integer_scores() {
    // 2^53+1 vs 2^53 differ by exactly 1: p0 = e/(e+1), not 0.5.
    let big = 9007199254740992u64;
    let r = handle_op("softmax", &json!({"scores":[big+1,big]})).unwrap();
    let p = r["probabilities"].as_array().unwrap();
    let expect = std::f64::consts::E / (std::f64::consts::E + 1.0);
    assert!(
        (p[0].as_f64().unwrap() - expect).abs() < 1e-12,
        "{r} expect {expect}"
    );
    let neg = -9007199254740992i64;
    let r = handle_op("softmax", &json!({"scores":[neg-1,neg]})).unwrap();
    let p = r["probabilities"].as_array().unwrap();
    assert!((p[1].as_f64().unwrap() - expect).abs() < 1e-12, "{r}");
}
#[test]
fn defect_train_hinge_work_budget_labels_and_text() {
    // Distinct labels multiply inner work: epochs*samples cap ignores labels x dim.
    let samples: Vec<_> = (0..2000)
        .map(|i| json!({"text":"the quick brown fox jumps","label":format!("l{i}")}))
        .collect();
    assert!(handle_op("train_hinge", &json!({"samples":samples,"epochs":1000})).is_err());
    // Total sample text budget: 100 samples x 100k chars.
    let big = "word ".repeat(20_000);
    let samples: Vec<_> = (0..100)
        .map(|i| json!({"text":big,"label":format!("l{}",i%2)}))
        .collect();
    assert!(handle_op("train_hinge", &json!({"samples":samples,"epochs":1})).is_err());
}
#[test]
fn defect_persona_northern_strike_separator() {
    // Source pattern northern.?strike: any single separator char, optional.
    for text in [
        "northern strike",
        "northern-strike",
        "northernstrike",
        "Northern Strike",
    ] {
        let r = handle_op("persona_label", &json!({"text":text})).unwrap();
        assert_eq!(r["label"], json!("northern_strike"), "{text} -> {r}");
    }
}
