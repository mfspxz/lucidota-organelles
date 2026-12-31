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
fn valid_validated_line_preserved() {
    let topics = vec!["rumour".to_string()];
    let out = validate(
        r#"{"line":"Ferry is late.","topic":"rumour","confidence":0.7}"#,
        &topics,
        140,
    )
    .unwrap();
    assert_eq!(out.line, "Ferry is late.");
    assert_eq!(out.confidence, 0.7);
}
#[test]
fn chat_input_strict() {
    for input in [
        json!({"messages":[{"role":"user","content":"hi"}],"temperature":2}),
        json!({"messages":[]}),
        json!({"messages":"hi"}),
        json!({"messages":[{"role":"admin","content":"hi"}]}),
        json!({"messages":[{"role":"user","content":42}]}),
        json!({"messages":[{"role":"user","content":"hi","name":"x"}]}),
        json!({"messages":[{"role":"user"}]}),
        json!({"messages":[{"role":"user","content":"hi"}],"model":42}),
        json!({"messages":[{"role":"user","content":"hi"}],"model":" stub "}),
        json!({"messages":[{"role":"user","content":"hi"}],"model":"m".repeat(5000)}),
        json!({"model":"stub"}),
        json!("hi"),
        json!(null),
    ] {
        assert!(call("chat", input.clone()).is_err(), "{input}");
    }
    let op = format!("{}\nINJECT", "x".repeat(5000));
    let e = call(&op, json!({})).unwrap_err();
    assert!(e.message.len() < 200 && !e.message.contains('\n'));
}
#[test]
fn npc_input_strict() {
    let base = json!({"npc_id":"marta","topic":"rumour","context":"ferry?"});
    for patch in [
        json!({"admin":true}),
        json!({"context":42}),
        json!({"context_hash":42}),
        json!({"model":42}),
        json!({"max_chars":"140"}),
        json!({"max_chars":0}),
        json!({"max_chars":501}),
        json!({"k":"2"}),
        json!({"k":6}),
        json!({"deadline_ms":0}),
        json!({"deadline_ms":30001}),
        json!({"allowed_topics":"rumour"}),
        json!({"allowed_topics":["rumour",42]}),
        json!({"allowed_topics":[]}),
        json!({"allowed_topics":["greeting"]}),
        json!({"npc_id":" marta"}),
        json!({"npc_id":"marta\u{200b}"}),
        json!({"topic":" rumour"}),
    ] {
        let mut input = base.clone();
        for (k, v) in patch.as_object().unwrap() {
            input[k] = v.clone();
        }
        assert!(call("npc_line", input.clone()).is_err(), "{input}");
    }
}
#[test]
fn manifest_schemas_closed_bounded_required() {
    let m = ref_model_call::organelle().manifest();
    assert_eq!(m.contracts.len(), 2);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
    }
    let chat = &m.contracts[0].input_schema;
    assert_eq!(chat["properties"]["messages"]["maxItems"], json!(128));
    assert_eq!(
        chat["properties"]["messages"]["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(chat["properties"]["model"]["maxLength"], json!(256));
    let npc = &m.contracts[1].input_schema;
    assert_eq!(npc["properties"]["npc_id"]["maxLength"], json!(256));
    assert_eq!(npc["properties"]["max_chars"]["maximum"], json!(500));
    assert_eq!(npc["properties"]["k"]["maximum"], json!(5));
    assert_eq!(npc["properties"]["deadline_ms"]["maximum"], json!(30000));
}
#[test]
fn validated_topic_mismatch_and_banned_evasions() {
    // Model returns a different allowed topic than requested: the
    // caller asked for rumour and must not silently receive greeting.
    let topics = vec!["greeting".to_string(), "rumour".to_string()];
    let req = ValidatedRequest {
        npc_id: "marta",
        topic: "rumour",
        context_hash: "c",
        allowed_topics: &topics,
        max_chars: 140,
        k: 0,
        deadline: Instant::now() + Duration::from_secs(5),
    };
    let (out, receipt) = run(&req, &NpcLimiter::new(30, 60_000), |_, _, _| {
        Ok(r#"{"line":"Hello there.","topic":"greeting","confidence":0.9}"#.to_string())
    });
    assert!(receipt.fallback_used, "topic mismatch must fall back");
    assert_eq!(out.topic, "rumour");
    for raw in [
        r#"{"line":"click javascript:alert(1)","topic":"rumour","confidence":0.5}"#,
        r#"{"line":"see data:text/html;base64,PHNjcmlwdD4=","topic":"rumour","confidence":0.5}"#,
        r#"{"line":"<svg onload=alert(1)>","topic":"rumour","confidence":0.5}"#,
        "{\"line\":\"bad\u{7f}char\",\"topic\":\"rumour\",\"confidence\":0.5}",
        "{\"line\":\"bad\u{85}char\",\"topic\":\"rumour\",\"confidence\":0.5}",
    ] {
        assert!(validate(raw, &topics, 140).is_err(), "{raw}");
    }
}
#[test]
fn limiter_total_and_past_instant_safe() {
    let lim = NpcLimiter::new(30, 60_000);
    let now = Instant::now();
    // A hit recorded "in the future" (clock step / direct API) must
    // not panic the next admission.
    assert!(lim.admit("marta", now + Duration::from_secs(60)));
    assert!(lim.admit("marta", now));
    // Distinct-id map is bounded: flooding ids cannot grow it forever.
    let lim2 = NpcLimiter::new(30, 60_000);
    let mut admitted_new = 0usize;
    for i in 0..20_000 {
        if lim2.admit(&format!("npc{i}"), now) {
            admitted_new += 1;
        }
    }
    assert!(
        admitted_new <= 10_000,
        "admitted {admitted_new} distinct ids"
    );
    assert!(lim2.admit("npc0", now), "existing id still admitted");
}
