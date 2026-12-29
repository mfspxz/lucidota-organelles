use ref_ternary_router::handle_op;
use serde_json::json;
#[test]
fn parse_context_exact() {
    assert_eq!(
        handle_op("parse_context", &json!({})).unwrap()["context"],
        json!({})
    );
    assert_eq!(
        handle_op("parse_context", &json!({"text":""})).unwrap()["context"],
        json!({})
    );
    assert_eq!(
        handle_op("parse_context", &json!({"text":"{\"a\":1}"})).unwrap()["context"],
        json!({"a":1})
    );
    assert!(handle_op("parse_context", &json!({"text":"[1]"})).is_err());
    assert!(handle_op("parse_context", &json!({"text":"{"})).is_err());
}
#[test]
fn route_packet_exact() {
    let o = handle_op(
        "route_packet",
        &json!({
        "packet":{"text_surface":"hello","normalized_intent":"greet","source":"cli",
                  "source_ref":"r1","ontology_terms":["a"],"epistemic_flag":"proven",
                  "payload":{"x":1}},
        "route":{"target":"cpu"}}),
    )
    .unwrap();
    assert_eq!(
        o["route"],
        json!({"target":"cpu","engine_channel":"cpu_fairyfuse_ternary","outbound_state":"draft_only"})
    );
    assert_eq!(o["backend_text"], json!("hello"));
    assert_eq!(o["backend_intent"], json!("greet"));
    assert_eq!(
        o["backend_context"],
        json!({"source":"cli","source_ref":"r1","ontology_terms":["a"],"epistemic_flag":"proven","payload":{"x":1}})
    );
}
#[test]
fn route_packet_defaults_exact() {
    let o = handle_op("route_packet", &json!({"packet":{},"route":{}})).unwrap();
    assert_eq!(o["backend_text"], json!(""));
    assert_eq!(o["backend_intent"], json!("bytewax_rete_bandit"));
    assert_eq!(
        o["backend_context"],
        json!({"source":null,"source_ref":null,"ontology_terms":[],"epistemic_flag":null,"payload":{}})
    );
    let o = handle_op(
        "route_packet",
        &json!({
        "packet":{"text_surface":"","raw_command":"raw","intent":"fallback-intent"},
        "route":{"engine_channel":"spoof","outbound_state":"sent"}}),
    )
    .unwrap();
    assert_eq!(o["backend_text"], json!("raw"));
    assert_eq!(o["backend_intent"], json!("fallback-intent"));
    assert_eq!(o["route"]["engine_channel"], json!("cpu_fairyfuse_ternary"));
    assert_eq!(o["route"]["outbound_state"], json!("draft_only"));
    let long = "a".repeat(5000);
    let o = handle_op("route_packet", &json!({"packet":{"text":long},"route":{}})).unwrap();
    assert_eq!(o["backend_text"].as_str().unwrap().chars().count(), 4096);
}
#[test]
fn heartbeat_exact() {
    let o = handle_op(
        "heartbeat",
        &json!({"created_at":"2026-12-29T00:00:00Z","cycle":3,"pid":42,"status":"ok"}),
    )
    .unwrap();
    assert_eq!(
        o,
        json!({"schema":"lucidota.fairyfuse.ternary_router_heartbeat.v1",
        "created_at":"2026-12-29T00:00:00Z","cycle":3,"pid":42,"always_on":true,
        "engine_channel":"cpu_fairyfuse_ternary","status":"ok"})
    );
}
#[test]
fn parse_route_malformed_rejected() {
    for v in [
        json!(123),
        json!(true),
        json!(null),
        json!({"a":1}),
        json!([1]),
    ] {
        assert!(
            handle_op("parse_context", &json!({"text":v})).is_err(),
            "{v}"
        );
    }
    for inp in [
        json!({"route":{}}),
        json!({"packet":null,"route":{}}),
        json!({"packet":"x","route":{}}),
        json!({"packet":{},"route":[]}),
        json!({"packet":{"text_surface":123},"route":{}}),
        json!({"packet":{"normalized_intent":7},"route":{}}),
        json!({"packet":{"ontology_terms":"a"},"route":{}}),
        json!({"packet":{"payload":[1]},"route":{}}),
        json!({"packet":{"source":7},"route":{}}),
    ] {
        assert!(handle_op("route_packet", &inp).is_err(), "{inp}");
    }
}
#[test]
fn heartbeat_malformed_rejected() {
    let ok = json!({"created_at":"t","cycle":3,"pid":42,"status":"ok"});
    for (k, v) in [
        ("created_at", json!("")),
        ("created_at", json!(7)),
        ("cycle", json!(-1)),
        ("cycle", json!(1.5)),
        ("cycle", json!("3")),
        ("cycle", json!(null)),
        ("pid", json!(0)),
        ("pid", json!(-1)),
        ("pid", json!("42")),
        ("status", json!("")),
        ("status", json!(7)),
        ("status", json!(null)),
    ] {
        let mut inp = ok.clone();
        inp[k] = v;
        assert!(handle_op("heartbeat", &inp).is_err(), "{k}");
    }
    assert!(handle_op("heartbeat", &json!({"created_at":"t"})).is_err());
    assert!(handle_op("nope", &json!({})).is_err());
}
