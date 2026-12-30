use ref_groq_tool::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved75() {
    let o = handle_op("payload", &json!({"model":"m","system":"s","prompt":"p"})).unwrap();
    assert_eq!(o["max_tokens"], json!(2048));
    assert_eq!(o["temperature"], json!(0.2));
    assert!(o.get("response_format").is_none());
    // absent allow_preview defaults true: preview model selectable
    let o = handle_op(
        "select",
        &json!({"route":"scout","active":["qwen/qwen3-32b"]}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("qwen/qwen3-32b"));
    assert_eq!(
        handle_op("retry_sleep", &json!({"attempt":3})).unwrap()["sleep_secs"],
        json!(null)
    );
    let o = handle_op("select", &json!({"route":"fallback","active":[]})).unwrap();
    assert_eq!(
        o["error"],
        json!("No available model for route='fallback' allow_preview=True. Active: []")
    );
}
#[test]
fn manifest_schemas_closed75() {
    let m = serde_json::to_value(manifest()).unwrap();
    let want: Vec<(&str, Vec<&str>)> = vec![
        (
            "select",
            vec!["route", "active", "allow_preview", "model_override"],
        ),
        (
            "payload",
            vec![
                "model",
                "system",
                "prompt",
                "max_tokens",
                "temperature",
                "json_mode",
            ],
        ),
        ("routes", vec![]),
        ("retry_sleep", vec!["attempt", "retries"]),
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
fn identity_and_echo_bounds75() {
    let e = handle_op("select", &json!({"route":"x".repeat(5000),"active":[]})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(handle_op(
        "select",
        &json!({"route":"scout","active":["x".repeat(4097)]})
    )
    .is_err());
    assert!(handle_op("select", &json!({"route":"scout","active":["a\nb"]})).is_err());
    assert!(handle_op(
        "select",
        &json!({"route":"scout","active":[],"model_override":"x".repeat(4097)})
    )
    .is_err());
    assert!(handle_op(
        "payload",
        &json!({"model":"x".repeat(4097),"system":"s","prompt":"p"})
    )
    .is_err());
    assert!(handle_op(
        "payload",
        &json!({"model":"a\nb","system":"s","prompt":"p"})
    )
    .is_err());
    let mut inp = json!({});
    inp["z".repeat(5000)] = json!(1);
    assert!(handle_op("routes", &inp).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
}
#[test]
fn optional_first_and_shape_cap75() {
    let e = handle_op("select", &json!({"allow_preview":"x"})).unwrap_err();
    assert!(e.message.contains("allow_preview"), "{}", e.message);
    let e = handle_op("select", &json!({"model_override":5})).unwrap_err();
    assert!(e.message.contains("model_override"), "{}", e.message);
    let e = handle_op("payload", &json!({"max_tokens":"x"})).unwrap_err();
    assert!(e.message.contains("max_tokens"), "{}", e.message);
    let e = handle_op("payload", &json!({"temperature":"x"})).unwrap_err();
    assert!(e.message.contains("temperature"), "{}", e.message);
    let e = handle_op("payload", &json!({"json_mode":"x"})).unwrap_err();
    assert!(e.message.contains("json_mode"), "{}", e.message);
    let e = handle_op("retry_sleep", &json!({"retries":"x"})).unwrap_err();
    assert!(e.message.contains("retries"), "{}", e.message);
    // active shape cap before cloning/conversion: mistyped tail must not mask it
    let mut active: Vec<serde_json::Value> = (0..100001).map(|i| json!(format!("m{i}"))).collect();
    active.push(json!(5));
    let e = handle_op("select", &json!({"route":"scout","active":active})).unwrap_err();
    assert!(e.message.contains("100000"), "{}", e.message);
}
#[test]
fn error_echo_budget75() {
    let active: Vec<serde_json::Value> = (0..10000).map(|i| json!(format!("model-{i}"))).collect();
    let o = handle_op("select", &json!({"route":"fallback","active":active})).unwrap();
    assert_eq!(o["ok"], json!(false));
    let err = o["error"].as_str().unwrap();
    assert!(err.len() < 8192, "{}", err.len());
    assert!(err.contains("10000"), "{err}");
}
#[test]
fn guard_property75() {
    for a in 0..10u64 {
        let o = handle_op("retry_sleep", &json!({"attempt":a,"retries":20})).unwrap();
        assert_eq!(o["sleep_secs"], json!(2u64.pow(a as u32)));
    }
    let o = handle_op("routes", &json!({})).unwrap();
    assert_eq!(o["route_chains"].as_array().unwrap().len(), 6);
    let o = handle_op("select", &json!({"route":"scout","active":["qwen/qwen3-32b","llama-3.3-70b-versatile"],"allow_preview":false})).unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
}
