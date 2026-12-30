use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-nt-w58-{tag}-{}", std::process::id()));
    let outbox = p.to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&outbox);
    let h = Host::new();
    h.set_write_roots(vec![std::env::temp_dir()]).unwrap();
    (h, outbox)
}
fn send(h: &Host, outbox: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    ref_notify::organelle_with_outbox(outbox.to_string()).handle(
        &CallContext::new("t", vec!["notify.send".into()]),
        h,
        "send",
        input,
    )
}
#[test]
fn valid_send_preserved() {
    let (h, outbox) = setup("valid");
    let out = send(
        &h,
        &outbox,
        json!({"channel": "café", "title": "Hi there", "body": ""}),
    )
    .unwrap();
    assert_eq!(out["queued"], json!(true));
    assert!(out.get("sent").is_none());
    let _ = std::fs::remove_dir_all(&outbox);
}
#[test]
fn unknown_fields_rejected_no_outbox() {
    // recipient/priority were silently dropped: queued != addressed/prioritized.
    let (h, outbox) = setup("unknown");
    for input in [
        json!({"channel": "c", "title": "T", "body": "B", "recipient": "alice"}),
        json!({"channel": "c", "title": "T", "body": "B", "priority": "urgent"}),
        json!({"channel": "c", "title": "T", "body": "B", "boddy": "x"}),
    ] {
        assert!(send(&h, &outbox, input.clone()).is_err(), "{input}");
    }
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn manifest_schema_closed() {
    let m = ref_notify::organelle().manifest();
    assert_eq!(
        m.contracts[0].input_schema["additionalProperties"],
        json!(false)
    );
}
#[test]
fn padded_or_blank_channel_rejected() {
    let (h, outbox) = setup("channel");
    for ch in [" ops", "ops ", "   ", "\tops"] {
        assert!(
            send(
                &h,
                &outbox,
                json!({"channel": ch, "title": "T", "body": "B"})
            )
            .is_err(),
            "{ch:?}"
        );
    }
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn control_or_blank_title_and_channel_rejected() {
    let (h, outbox) = setup("control");
    for input in [
        json!({"channel": "ops\nx", "title": "T", "body": "B"}),
        json!({"channel": "c", "title": "Hi\r\nInjected: x", "body": "B"}),
        json!({"channel": "c", "title": "   ", "body": "B"}),
        json!({"channel": "c\u{7}", "title": "T", "body": "B"}),
    ] {
        assert!(send(&h, &outbox, input.clone()).is_err(), "{input}");
    }
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn padded_title_rejected_body_untouched() {
    let (h, outbox) = setup("padded-title");
    assert!(send(
        &h,
        &outbox,
        json!({"channel": "c", "title": " Hi ", "body": "B"})
    )
    .is_err());
    // Body padding/newlines are content, preserved exactly.
    let out = send(
        &h,
        &outbox,
        json!({"channel": "c", "title": "Hi", "body": "  padded\nbody  "}),
    )
    .unwrap();
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(out["outbox_path"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(stored["body"], json!("  padded\nbody  "));
    let _ = std::fs::remove_dir_all(&outbox);
}
