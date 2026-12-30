use ref_groq_tool::handle_op;
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    // absent allow_preview defaults true, absent payload optionals default
    let o = handle_op(
        "select",
        &json!({"route":"scout","active":["qwen/qwen3-32b"]}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("qwen/qwen3-32b"));
    let o = handle_op("payload", &json!({"model":"m","system":"s","prompt":"p"})).unwrap();
    assert_eq!(o["max_tokens"], json!(2048));
    assert_eq!(o["temperature"], json!(0.2));
    assert_eq!(
        handle_op("retry_sleep", &json!({"attempt":2})).unwrap()["sleep_secs"],
        json!(null)
    );
}
#[test]
fn unknown_fields_rejected() {
    // typo'd optional silently fell back to default true
    assert!(handle_op(
        "select",
        &json!({"route":"scout","active":[],"allow_previe":false})
    )
    .is_err());
    assert!(handle_op(
        "payload",
        &json!({"model":"m","system":"s","prompt":"p","temperatue":0})
    )
    .is_err());
    // routes ignored arbitrary input entirely
    assert!(handle_op("routes", &json!({"route":"scout"})).is_err());
    assert!(handle_op("retry_sleep", &json!({"attempt":1,"retries":3,"zz":1})).is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("routes", &json!([])).is_err());
    assert!(handle_op("select", &json!("scout")).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let big: Vec<String> = (0..100_001).map(|i| format!("m{i}")).collect();
    assert!(handle_op("select", &json!({"route":"scout","active":big})).is_err());
    let huge = "x".repeat(1_000_001);
    assert!(handle_op("payload", &json!({"model":"m","system":"s","prompt":huge})).is_err());
}
#[test]
fn padded_identities_rejected() {
    // padded active entry silently never matches the chain
    assert!(handle_op(
        "select",
        &json!({"route":"scout","active":[" qwen/qwen3-32b "]})
    )
    .is_err());
    assert!(handle_op(
        "select",
        &json!({"route":"scout","active":["llama-3.3-70b-versatile"],"model_override":" llama-3.3-70b-versatile"})
    )
    .is_err());
    assert!(handle_op("payload", &json!({"model":" m ","system":"s","prompt":"p"})).is_err());
    assert!(handle_op("select", &json!({"route":" scout","active":[]})).is_err());
}
#[test]
fn numeric_edges() {
    // -0.0 temperature normalized, not echoed as -0.0
    let o = handle_op(
        "payload",
        &json!({"model":"m","system":"s","prompt":"p","temperature":-0.0}),
    )
    .unwrap();
    assert!(o["temperature"].as_f64().unwrap().is_sign_positive());
    // absurd max_tokens accepted verbatim before
    assert!(handle_op(
        "payload",
        &json!({"model":"m","system":"s","prompt":"p","max_tokens":18446744073709551615u64})
    )
    .is_err());
}
