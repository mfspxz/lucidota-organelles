use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;

fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-nt-w28-{tag}-{}", std::process::id()));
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
fn exact_envelope_queued_never_sent() {
    let (h, outbox) = setup("exact");
    let out = send(&h, &outbox, json!({"channel":"ops","title":"Hi","body":""})).unwrap();
    assert_eq!(out["queued"], json!(true));
    assert!(out.get("sent").is_none());
    let id = out["id"].as_str().unwrap();
    assert_eq!(id.len(), 64);
    assert!(id
        .chars()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(out["outbox_path"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(stored["channel"], json!("ops"));
    assert_eq!(stored["title"], json!("Hi"));
    assert_eq!(stored["body"], json!(""));
    assert!(stored["queued_at"].as_str().unwrap().contains('T'));
    let _ = std::fs::remove_dir_all(&outbox);
}

#[test]
fn missing_or_mistyped_fields_rejected_no_outbox_created() {
    let (h, outbox) = setup("missing");
    for input in [
        json!({"title":"T","body":"B"}),
        json!({"channel":"c","body":"B"}),
        json!({"channel":"c","title":"T"}),
        json!({"channel":1,"title":"T","body":"B"}),
        json!({"channel":"c","title":null,"body":"B"}),
        json!({"channel":"c","title":"T","body":true}),
        json!({"channel":"","title":"T","body":"B"}),
        json!({"channel":"c","title":"","body":"B"}),
        json!("nope"),
        json!(null),
    ] {
        assert!(send(&h, &outbox, input.clone()).is_err(), "{input}");
    }
    assert!(!std::path::Path::new(&outbox).exists());
}

#[test]
fn oversize_fields_rejected() {
    let (h, outbox) = setup("oversize");
    for input in [
        json!({"channel":"c".repeat(257),"title":"T","body":"B"}),
        json!({"channel":"c","title":"t".repeat(4097),"body":"B"}),
        json!({"channel":"c","title":"T","body":"b".repeat(100_001)}),
    ] {
        assert!(send(&h, &outbox, input).is_err());
    }
    assert!(!std::path::Path::new(&outbox).exists());
    // Boundary sizes are accepted.
    let ok = send(
        &h,
        &outbox,
        json!({"channel":"c".repeat(256),"title":"t".repeat(4096),"body":"b".repeat(100_000)}),
    )
    .unwrap();
    assert_eq!(ok["queued"], json!(true));
    let _ = std::fs::remove_dir_all(&outbox);
}

#[test]
fn unknown_op_rejected() {
    let (h, outbox) = setup("op");
    let org = ref_notify::organelle_with_outbox(outbox.clone());
    assert!(org
        .handle(
            &CallContext::new("t", vec![]),
            &*h,
            "deliver",
            json!({"channel":"c","title":"t","body":"b"})
        )
        .is_err());
    assert!(!std::path::Path::new(&outbox).exists());
}

#[test]
fn distinct_notifications_distinct_files() {
    let (h, outbox) = setup("distinct");
    let a = send(&h, &outbox, json!({"channel":"c","title":"A","body":"1"})).unwrap();
    let b = send(&h, &outbox, json!({"channel":"c","title":"B","body":"2"})).unwrap();
    assert_ne!(a["id"], b["id"]);
    assert_eq!(std::fs::read_dir(&outbox).unwrap().count(), 2);
    let _ = std::fs::remove_dir_all(&outbox);
}

#[test]
fn unicode_preserved_exactly() {
    let (h, outbox) = setup("unicode");
    let out = send(
        &h,
        &outbox,
        json!({"channel":"café","title":"Héllo → 世界","body":"emoji 🦀\nline2"}),
    )
    .unwrap();
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(out["outbox_path"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(stored["title"], json!("Héllo → 世界"));
    assert_eq!(stored["body"], json!("emoji 🦀\nline2"));
    let _ = std::fs::remove_dir_all(&outbox);
}
