use organelle_host::{CallContext, Host};
use ref_model_call::validated::{run, validate, NpcLimiter, ValidatedRequest};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    let h = Host::new();
    ref_model_call::organelle().handle(
        &CallContext::new("t", vec!["model.call".into()]),
        &*h,
        op,
        input,
    )
}
#[test]
fn valid_chat_and_validated_line_preserved() {
    let out = call(
        "chat",
        json!({"messages":[{"role":"user","content":"hello"}]}),
    )
    .unwrap();
    assert_eq!(out["reply"], json!("stub-echo: hello"));
    let topics = vec!["rumour".to_string()];
    assert!(validate(
        r#"{"line":"Ferry is late.","topic":"rumour","confidence":0.7}"#,
        &topics,
        140
    )
    .is_ok());
}
#[test]
fn defect_bad_input_rejected_and_integral_float_accepted() {
    for (op, input) in [
        (
            "chat",
            json!({"messages":[{"role":"user","content":"hi"}],"admin":true}),
        ),
        ("chat", json!({"messages":"hi"})),
        (
            "npc_line",
            json!({"npc_id":"marta","topic":"rumour","max_chars":"140"}),
        ),
        ("npc_line", json!({"npc_id":42,"topic":"rumour"})),
    ] {
        let e = call(op, input).unwrap_err();
        assert_eq!(e.code, "rejected", "{op}: {}", e.message);
    }
    // JSON-schema integer accepts 140.0; the handler must too.
    let out = call(
        "npc_line",
        json!({"npc_id":"marta","topic":"rumour","context":"ferry?","max_chars":140.0,"k":0.0}),
    )
    .unwrap();
    assert_eq!(out["stub"], json!(true));
}
#[test]
fn defect_echo_masked_and_extended_invisible_identity() {
    let field = format!("admin\u{202e}{}", "x".repeat(200));
    let mut input = json!({"messages":[{"role":"user","content":"hi"}]});
    input[field] = json!(true);
    let e = call("chat", input).unwrap_err();
    assert!(!e.message.contains('\u{202e}'), "{:?}", e.message);
    assert!(e.message.contains('\u{2026}'), "{:?}", e.message);
    for bad in [
        "marta\u{fe0f}",
        "marta\u{e0041}",
        "marta\u{3164}",
        "marta\u{00ad}",
    ] {
        assert!(
            call("npc_line", json!({"npc_id":bad,"topic":"rumour"})).is_err(),
            "{bad:?}"
        );
        assert!(
            call(
                "chat",
                json!({"messages":[{"role":"user","content":"hi"}],"model":bad})
            )
            .is_err(),
            "model {bad:?}"
        );
    }
}
#[test]
fn defect_validated_banned_evasions_and_bidi_line() {
    let topics = vec!["rumour".to_string()];
    for line in [
        "click java\u{00ad}script:alert(1)",
        "see https\u{2060}://evil.example",
        "click java script:alert(1)",
        "see https ://evil.example",
        "data: text/html;base64,PHNjcmlwdD4=",
        "Ferry \u{202e}etal si",
        "Ferry\u{fe0f} is late",
    ] {
        let raw = json!({"line":line,"topic":"rumour","confidence":0.5}).to_string();
        assert!(validate(&raw, &topics, 140).is_err(), "{line:?}");
    }
}
#[test]
fn defect_run_retry_and_limiter_bounds() {
    let topics = vec!["rumour".to_string()];
    let req = ValidatedRequest {
        npc_id: "marta",
        topic: "rumour",
        context_hash: "c",
        allowed_topics: &topics,
        max_chars: 140,
        k: 100,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    let mut calls = 0u32;
    let (_, receipt) = run(&req, &NpcLimiter::new(30, 60_000), |_, _, _| {
        calls += 1;
        Ok("not json".to_string())
    });
    assert!(calls <= 6, "k=100 retried {calls} times");
    assert!(receipt.attempts <= 6);
    // A zero window must not disable the limiter.
    let lim = NpcLimiter::new(1, 0);
    let now = Instant::now();
    assert!(lim.admit("marta", now));
    assert!(!lim.admit("marta", now), "zero window disabled the limiter");
}
