use ref_groq_chat::handle_op;
use serde_json::json;

#[test]
fn build_messages_exact() {
    let out = handle_op(
        "build_messages",
        &json!({"system": "be terse", "prompt": "hi"}),
    )
    .unwrap();
    assert_eq!(
        out,
        json!({"messages": [
            {"role": "system", "content": "be terse"},
            {"role": "user", "content": "hi"}]})
    );
    // Blank system is omitted (upstream semantics), prompt kept verbatim.
    let out = handle_op("build_messages", &json!({"system": "  ", "prompt": " hi "})).unwrap();
    assert_eq!(
        out,
        json!({"messages": [{"role": "user", "content": " hi "}]})
    );
}

#[test]
fn build_messages_malformed_rejected() {
    // system/prompt are manifest-required: mistyped/missing must not
    // silently become "" / an empty user turn.
    for bad in [
        json!({"prompt": "hi"}),
        json!({"system": "s"}),
        json!({"system": 5, "prompt": "hi"}),
        json!({"system": null, "prompt": "hi"}),
        json!({"system": "s", "prompt": 5}),
        json!({"system": "s", "prompt": ""}),
        json!({"system": "s", "prompt": "   "}),
        json!({}),
    ] {
        assert!(handle_op("build_messages", &bad).is_err(), "{bad}");
    }
}

#[test]
fn message_receipts_exact() {
    let out = handle_op(
        "message_receipts",
        &json!({"messages": [
            {"role": "user", "content": "hello"},
            {"role": "assistant", "content": "héllo"}]}),
    )
    .unwrap();
    assert_eq!(
        out,
        json!({"receipts": [
            {"role": "user", "content_chars": 5,
             "content_sha256": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"},
            {"role": "assistant", "content_chars": 5,
             "content_sha256": "3c48591d8d098a4538f5e013dfcf406e948eac4d3277b10bf614e295d6068179"}]})
    );
    // log_prompts opt-in includes the text; default never does.
    let out = handle_op(
        "message_receipts",
        &json!({"messages": [{"role": "user", "content": "hello"}],
                "log_prompts": true}),
    )
    .unwrap();
    assert_eq!(out["receipts"][0]["content_text"], json!("hello"));
}

#[test]
fn message_receipts_malformed_rejected() {
    // Missing/mistyped messages or fields must not invent empty receipts
    // (sha256 of ""); mistyped log_prompts must not silently default.
    for bad in [
        json!({}),
        json!({"messages": "hi"}),
        json!({"messages": []}),
        json!({"messages": [5]}),
        json!({"messages": [{"content": "hi"}]}),
        json!({"messages": [{"role": "user"}]}),
        json!({"messages": [{"role": 5, "content": "hi"}]}),
        json!({"messages": [{"role": " ", "content": "hi"}]}),
        json!({"messages": [{"role": "user", "content": 5}]}),
        json!({"messages": [{"role": "user", "content": null}]}),
        json!({"messages": [{"role": "user", "content": "hi"}],
               "log_prompts": "yes"}),
        json!({"messages": [{"role": "user", "content": "hi"}],
               "log_prompts": null}),
    ] {
        assert!(handle_op("message_receipts", &bad).is_err(), "{bad}");
    }
}

#[test]
fn payload_exact() {
    let msgs = json!([{"role": "user", "content": "hi"}]);
    let out = handle_op(
        "payload",
        &json!({"model": "llama-3.1-8b-instant", "messages": msgs}),
    )
    .unwrap();
    assert_eq!(
        out,
        json!({"model": "llama-3.1-8b-instant",
               "messages": [{"role": "user", "content": "hi"}],
               "base_url": "https://api.groq.com/openai/v1"})
    );
}

#[test]
fn payload_malformed_rejected() {
    // model/messages are manifest-required: no silent default model, no
    // null/any-type messages passthrough.
    for bad in [
        json!({"messages": [{"role": "user", "content": "hi"}]}),
        json!({"model": "m"}),
        json!({"model": 5, "messages": [{"role": "user", "content": "hi"}]}),
        json!({"model": "  ", "messages": [{"role": "user", "content": "hi"}]}),
        json!({"model": "m", "messages": null}),
        json!({"model": "m", "messages": "hi"}),
        json!({"model": "m", "messages": []}),
        json!({"model": "m", "messages": [{"role": "user"}]}),
        json!({"model": "m", "messages": [5]}),
        json!({}),
    ] {
        assert!(handle_op("payload", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("bogus", &json!({})).is_err());
}
