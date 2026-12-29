use ref_groq_tool::handle_op;
use serde_json::json;
#[test]
fn select_exact() {
    let o = handle_op(
        "select",
        &json!({"route":"scout","active":["llama-3.3-70b-versatile","qwen/qwen3-32b"]}),
    )
    .unwrap();
    assert_eq!(o["ok"], json!(true));
    assert_eq!(o["model"], json!("qwen/qwen3-32b"));
    assert_eq!(
        o["chain"],
        json!([
            "qwen/qwen3-32b",
            "openai/gpt-oss-120b",
            "llama-3.3-70b-versatile"
        ])
    );
    let o = handle_op(
        "select",
        &json!({"route":"reason","active":["qwen/qwen3-32b","openai/gpt-oss-120b"]}),
    )
    .unwrap();
    assert_eq!(o["model"], json!("openai/gpt-oss-120b"));
    let o = handle_op("select", &json!({"route":"scout","active":["qwen/qwen3-32b","llama-3.3-70b-versatile"],"allow_preview":false})).unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
    let o = handle_op("select", &json!({"route":"fallback","active":[]})).unwrap();
    assert_eq!(o["ok"], json!(false));
    assert_eq!(
        o["error"],
        json!("No available model for route='fallback' allow_preview=True. Active: []")
    );
}
#[test]
fn select_override_exact() {
    let o = handle_op("select", &json!({"route":"scout","active":["llama-3.3-70b-versatile"],"model_override":"llama-3.3-70b-versatile"})).unwrap();
    assert_eq!(o["model"], json!("llama-3.3-70b-versatile"));
    let o = handle_op(
        "select",
        &json!({"route":"scout","active":[],"model_override":"x"}),
    )
    .unwrap();
    assert_eq!(
        o["error"],
        json!("--model 'x' is not active on Groq right now")
    );
    let o = handle_op("select", &json!({"route":"scout","active":["qwen/qwen3-32b"],"model_override":"qwen/qwen3-32b","allow_preview":false})).unwrap();
    assert_eq!(o["error"], json!("--model 'qwen/qwen3-32b' is a preview model; use --allow-preview or pick a stable model"));
}
#[test]
fn payload_and_routes_exact() {
    let o = handle_op("payload", &json!({"model":"m","system":"s","prompt":"p"})).unwrap();
    assert_eq!(
        o,
        json!({"model":"m","messages":[{"role":"system","content":"s"},{"role":"user","content":"p"}],"max_tokens":2048,"temperature":0.2})
    );
    let o = handle_op("payload", &json!({"model":"m","system":"s","prompt":"p","max_tokens":10,"temperature":0,"json_mode":true})).unwrap();
    assert_eq!(o["max_tokens"], json!(10));
    assert_eq!(o["temperature"], json!(0.0));
    assert_eq!(o["response_format"], json!({"type":"json_object"}));
    let o = handle_op("routes", &json!({})).unwrap();
    assert_eq!(o["route_chains"].as_array().unwrap().len(), 6);
    assert_eq!(
        o["system_prompts"][1],
        json!({"route":"json","system":"You return valid JSON only. No prose. No markdown fences."})
    );
    assert_eq!(o["preview_models"], json!(["qwen/qwen3-32b"]));
    assert_eq!(
        o["stable_models"],
        json!(["llama-3.3-70b-versatile", "openai/gpt-oss-120b"])
    );
}
#[test]
fn retry_sleep_exact() {
    assert_eq!(
        handle_op("retry_sleep", &json!({"attempt":0,"retries":3})).unwrap()["sleep_secs"],
        json!(1)
    );
    assert_eq!(
        handle_op("retry_sleep", &json!({"attempt":3,"retries":5})).unwrap()["sleep_secs"],
        json!(8)
    );
    assert_eq!(
        handle_op("retry_sleep", &json!({"attempt":5,"retries":5})).unwrap()["sleep_secs"],
        json!(null)
    );
    assert_eq!(
        handle_op("retry_sleep", &json!({"attempt":63,"retries":64})).unwrap()["sleep_secs"],
        json!(9223372036854775808u64)
    );
}
#[test]
fn select_malformed_rejected() {
    for inp in [
        json!({"route":"nope","active":[]}),
        json!({"route":"scout"}),
        json!({"route":"scout","active":"x"}),
        json!({"route":"scout","active":[1]}),
        json!({"route":"scout","active":[],"allow_preview":"false"}),
        json!({"route":"scout","active":[],"allow_preview":0}),
        json!({"route":"scout","active":[],"allow_preview":null}),
        json!({"route":"scout","active":[],"model_override":123}),
        json!({"route":"scout","active":[],"model_override":true}),
        json!({"route":"scout","active":[],"model_override":null}),
        json!({"route":"scout","active":[],"model_override":""}),
    ] {
        assert!(handle_op("select", &inp).is_err(), "{inp}");
    }
}
#[test]
fn payload_retry_malformed_rejected() {
    let base = json!({"model":"m","system":"s","prompt":"p"});
    for (k, v) in [
        ("max_tokens", json!("10")),
        ("max_tokens", json!(-1)),
        ("max_tokens", json!(0)),
        ("max_tokens", json!(1.5)),
        ("max_tokens", json!(true)),
        ("max_tokens", json!(null)),
        ("temperature", json!("0.2")),
        ("temperature", json!(-0.1)),
        ("temperature", json!(2.1)),
        ("temperature", json!(true)),
        ("json_mode", json!("true")),
        ("json_mode", json!(1)),
        ("model", json!("")),
        ("model", json!(7)),
    ] {
        let mut inp = base.clone();
        inp[k] = v;
        assert!(handle_op("payload", &inp).is_err(), "{k}");
    }
    for inp in [
        json!({"attempt":"1","retries":3}),
        json!({"attempt":-1,"retries":3}),
        json!({"attempt":1.5,"retries":3}),
        json!({"attempt":true,"retries":3}),
        json!({"attempt":1,"retries":"3"}),
        json!({"attempt":64,"retries":65}),
        json!({"attempt":100,"retries":200}),
        json!({"retries":3}),
    ] {
        assert!(handle_op("retry_sleep", &inp).is_err(), "{inp}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
