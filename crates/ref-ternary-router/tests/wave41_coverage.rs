use ref_ternary_router::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_rejected_all_ops() {
    assert!(handle_op("parse_context", &json!({"text":"{}","extra":1})).is_err());
    assert!(handle_op("route_packet", &json!({"packet":{},"route":{},"extra":1})).is_err());
    // Typo'd packet field silently fell back to empty text.
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"text_surfac":"hi"},"route":{}})
    )
    .is_err());
    assert!(handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":1,"pid":2,"status":"ok","extra":1})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_nonobject_rejected() {
    assert_eq!(handle_op("nope", &json!({})).unwrap_err().code, "not_found");
    for op in ["parse_context", "route_packet", "heartbeat"] {
        assert!(handle_op(op, &json!([])).is_err(), "{op}");
        assert!(handle_op(op, &json!("x")).is_err(), "{op}");
    }
}
#[test]
fn caps_rejected() {
    let big_ctx = format!("{{\"a\":\"{}\"}}", "a".repeat(1_000_001));
    assert!(handle_op("parse_context", &json!({"text":big_ctx})).is_err());
    let terms: Vec<String> = (0..100_001).map(|i| format!("t{i}")).collect();
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"ontology_terms":terms},"route":{}})
    )
    .is_err());
    let big_text = "a".repeat(1_000_001);
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"text":big_text},"route":{}})
    )
    .is_err());
}
#[test]
fn whitespace_identities_rejected() {
    for inp in [
        json!({"created_at":" ","cycle":1,"pid":2,"status":"ok"}),
        json!({"created_at":" t ","cycle":1,"pid":2,"status":"ok"}),
        json!({"created_at":"t","cycle":1,"pid":2,"status":" ok "}),
        json!({"created_at":"t","cycle":1,"pid":2,"status":" "}),
    ] {
        assert!(handle_op("heartbeat", &inp).is_err(), "{inp}");
    }
    for pkt in [
        json!({"intent":" greet "}),
        json!({"intent":" "}),
        json!({"source":" cli "}),
        json!({"source_ref":" r1"}),
        json!({"epistemic_flag":"proven "}),
    ] {
        assert!(handle_op("route_packet", &json!({"packet":pkt,"route":{}})).is_err());
    }
}
#[test]
fn ontology_terms_strict() {
    for terms in [
        json!([123]),
        json!([" "]),
        json!([" a"]),
        json!(["a", "a"]),
        json!([null]),
    ] {
        assert!(
            handle_op(
                "route_packet",
                &json!({"packet":{"ontology_terms":terms},"route":{}})
            )
            .is_err(),
            "{terms}"
        );
    }
}
#[test]
fn defaults_and_passthrough_preserved() {
    assert_eq!(
        handle_op("parse_context", &json!({})).unwrap()["context"],
        json!({})
    );
    assert_eq!(
        handle_op("parse_context", &json!({"text":""})).unwrap()["context"],
        json!({})
    );
    let o = handle_op(
        "route_packet",
        &json!({"packet":{},"route":{"target":"cpu","extra":[1]}}),
    )
    .unwrap();
    assert_eq!(o["backend_text"], json!(""));
    assert_eq!(o["backend_intent"], json!("bytewax_rete_bandit"));
    assert_eq!(o["route"]["extra"], json!([1]));
    let o = handle_op("route_packet", &json!({"packet":{"text_surface":"","raw_command":"raw","intent":"","payload":{"any":[1,{"x":2}]}},"route":{}})).unwrap();
    assert_eq!(o["backend_text"], json!("raw"));
    assert_eq!(o["backend_intent"], json!("bytewax_rete_bandit"));
    assert_eq!(o["backend_context"]["payload"], json!({"any":[1,{"x":2}]}));
}
