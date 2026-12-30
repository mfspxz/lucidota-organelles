//! Wave66: closed schemas (log_prompts declared), padded role/model
//! refused, total content budget. Composition: 1 valid + 3 defect + 2 guard.
use ref_groq_chat::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved() {
    let o = handle_op("build_messages", &json!({"system":"s","prompt":"p"})).unwrap();
    assert_eq!(o["messages"].as_array().unwrap().len(), 2);
    let p = handle_op(
        "payload",
        &json!({"model":"m","messages":[{"role":"user","content":"hi"}]}),
    )
    .unwrap();
    assert_eq!(p["model"], json!("m"));
}
#[test]
fn schema_closed_optional_declared() {
    let want: [(&str, &[&str]); 3] = [
        ("build_messages", &["system", "prompt"]),
        ("message_receipts", &["messages", "log_prompts"]),
        ("payload", &["model", "messages"]),
    ];
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        let fields = want.iter().find(|(op, _)| *op == c.op).unwrap().1;
        for f in fields {
            assert!(
                c.input_schema["properties"].get(f).is_some(),
                "{} {f}",
                c.op
            );
        }
        if c.op != "build_messages" {
            assert_eq!(c.input_schema["properties"]["messages"]["maxItems"], 100000);
        }
    }
}
#[test]
fn padded_role_or_model_refused() {
    assert!(handle_op(
        "payload",
        &json!({"model":" m ","messages":[{"role":"user","content":"hi"}]})
    )
    .is_err());
    assert!(handle_op(
        "message_receipts",
        &json!({"messages":[{"role":" user ","content":"hi"}]})
    )
    .is_err());
}
#[test]
fn total_content_budget_enforced() {
    // Per-message cap alone allows 100000 x 1000000 chars of hashing/cloning.
    let msgs: Vec<_> = (0..11)
        .map(|_| json!({"role":"user","content":"x".repeat(1_000_000)}))
        .collect();
    assert!(handle_op("message_receipts", &json!({"messages":msgs})).is_err());
}
#[test]
fn guard_log_prompts_absent_default_no_text() {
    let o = handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":"secret"}]}),
    )
    .unwrap();
    assert!(o["receipts"][0].get("content_text").is_none());
    assert_eq!(o["receipts"][0]["content_chars"], json!(6));
}
#[test]
fn guard_receipt_sha256_known_vector() {
    let o = handle_op(
        "message_receipts",
        &json!({"messages":[{"role":"user","content":"abc"}]}),
    )
    .unwrap();
    assert_eq!(
        o["receipts"][0]["content_sha256"],
        json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
}
