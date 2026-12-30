use ref_ternary_router::{handle_op, manifest};
use serde_json::{json, Value};
#[test]
fn valid_semantics_preserved74() {
    let o = handle_op("route_packet", &json!({"packet":{"text_surface":"hello","normalized_intent":"greet","source":"cli"},"route":{"target":"cpu"}})).unwrap();
    assert_eq!(o["backend_text"], json!("hello"));
    assert_eq!(o["backend_intent"], json!("greet"));
    assert_eq!(o["route"]["outbound_state"], json!("draft_only"));
    let o = handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":3,"pid":42,"status":"ok"}),
    )
    .unwrap();
    assert_eq!(o["always_on"], json!(true));
    assert_eq!(
        handle_op("parse_context", &json!({})).unwrap()["context"],
        json!({})
    );
}
#[test]
fn manifest_schemas_closed74() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        assert!(s["properties"].is_object(), "{}", c["op"]);
    }
    let by = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]
            .clone()
    };
    assert!(by("parse_context")["properties"].get("text").is_some());
    assert_eq!(by("parse_context")["required"], json!([]));
    assert!(by("route_packet")["properties"].get("packet").is_some());
    assert!(by("heartbeat")["properties"].get("status").is_some());
}
#[test]
fn identity_bounds74() {
    let long = "x".repeat(4097);
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"intent":long},"route":{}})
    )
    .is_err());
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"source":"a\nb"},"route":{}})
    )
    .is_err());
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"ontology_terms":["x".repeat(4097)]},"route":{}})
    )
    .is_err());
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"ontology_terms":["a\tb"]},"route":{}})
    )
    .is_err());
    assert!(handle_op(
        "heartbeat",
        &json!({"created_at":"x".repeat(4097),"cycle":1,"pid":2,"status":"ok"})
    )
    .is_err());
    assert!(handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":1,"pid":2,"status":"a\nb"})
    )
    .is_err());
}
#[test]
fn passthrough_budget74() {
    // payload/route cloned into output with no node/depth/total-size budget
    let p = json!({"a":"x".repeat(600000),"b":"y".repeat(600000)});
    assert!(handle_op("route_packet", &json!({"packet":{"payload":p},"route":{}})).is_err());
    let r = json!({"a":"x".repeat(600000),"b":"y".repeat(600000)});
    assert!(handle_op("route_packet", &json!({"packet":{},"route":r})).is_err());
    let mut deep = json!(1);
    for _ in 0..150 {
        deep = Value::Array(vec![deep]);
    }
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"payload":{"d":deep}},"route":{}})
    )
    .is_err());
    let wide: Vec<_> = (0..100001).map(|i| json!(i)).collect();
    assert!(handle_op("route_packet", &json!({"packet":{},"route":{"w":wide}})).is_err());
}
#[test]
fn masking_and_echo74() {
    let e = handle_op(
        "route_packet",
        &json!({"packet":{"text_surface":123},"route":[]}),
    )
    .unwrap_err();
    assert!(e.message.contains("route"), "{}", e.message);
    let mut inp = json!({});
    inp["z".repeat(5000)] = json!(1);
    let e = handle_op("parse_context", &inp).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    let e = handle_op(&"z".repeat(5000), &json!({})).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
}
#[test]
fn guard_property74() {
    let o = handle_op(
        "route_packet",
        &json!({"packet":{},"route":{"engine_channel":"spoof","outbound_state":"sent"}}),
    )
    .unwrap();
    assert_eq!(o["backend_intent"], json!("bytewax_rete_bandit"));
    assert_eq!(o["route"]["engine_channel"], json!("cpu_fairyfuse_ternary"));
    assert_eq!(o["route"]["outbound_state"], json!("draft_only"));
    let o = handle_op("route_packet", &json!({"packet":{"text":"a".repeat(5000),"source":null,"ontology_terms":null,"payload":null},"route":{}})).unwrap();
    assert_eq!(o["backend_text"].as_str().unwrap().chars().count(), 4096);
    assert_eq!(o["backend_context"]["ontology_terms"], json!([]));
    assert_eq!(o["backend_context"]["payload"], json!({}));
}
