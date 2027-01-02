// Wave125: ref-notify 22 -> 28. 1 valid + 5 defect.
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-nt-w125-{tag}-{}", std::process::id()));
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
fn valid_send_preserved_wave125() {
    let (h, outbox) = setup("valid");
    let out = send(
        &h,
        &outbox,
        json!({"channel":"ops","title":"Hi","body":"  padded body  "}),
    )
    .unwrap();
    assert_eq!(out["queued"], json!(true));
    assert!(out.get("sent").is_none());
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(out["outbox_path"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(stored["body"], json!("  padded body  "));
    let _ = std::fs::remove_dir_all(&outbox);
}
#[test]
fn defect_echo_and_identity_extended_invisible() {
    let (h, outbox) = setup("echo");
    let e = ref_notify::organelle_with_outbox(outbox.clone())
        .handle(
            &CallContext::new("t", vec![]),
            &*h,
            &format!("send\u{fe0f}{}", "x".repeat(5000)),
            json!({}),
        )
        .unwrap_err();
    assert!(
        !e.message.contains('\u{fe0f}') && e.message.contains('\u{2026}'),
        "{:?}",
        e.message
    );
    // Extended invisibles in channel (identity) were accepted.
    for ch in ["ops\u{fe0f}", "ops\u{115f}", "ops\u{e0001}", "ops\u{034f}"] {
        assert!(
            send(&h, &outbox, json!({"channel":ch,"title":"T","body":"B"})).is_err(),
            "{ch:?}"
        );
    }
    assert!(!std::path::Path::new(&outbox).exists());
    // But legitimate emoji joiner/variation-selector in a title was rejected.
    let out = send(
        &h,
        &outbox,
        json!({"channel":"ops",
        "title":"family \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} heart \u{2764}\u{fe0f}",
        "body":"B"}),
    )
    .unwrap();
    assert_eq!(out["queued"], json!(true));
    let _ = std::fs::remove_dir_all(&outbox);
}
#[test]
fn defect_non_object_and_field_errors_distinct() {
    let (h, outbox) = setup("distinct");
    // Non-object input fell through to a misleading channel error.
    let e = send(&h, &outbox, json!("nope")).unwrap_err();
    assert!(
        e.message.contains("object") && e.code == "rejected",
        "{}",
        e.message
    );
    let e = send(&h, &outbox, json!({"title":"T","body":"B"})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = send(&h, &outbox, json!({"channel":1,"title":"T","body":"B"})).unwrap_err();
    assert!(
        e.message.contains("string") && !e.message.contains("missing"),
        "{}",
        e.message
    );
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
#[cfg(unix)]
fn defect_outbox_dir_not_world_readable() {
    use std::os::unix::fs::PermissionsExt;
    let (h, outbox) = setup("dirmode");
    let out = send(
        &h,
        &outbox,
        json!({"channel":"c","title":"T","body":"secret-ish"}),
    )
    .unwrap();
    assert_eq!(out["queued"], json!(true));
    // File was 0600 (wave90) but the created outbox dir was world-readable.
    let mode = std::fs::metadata(&outbox).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700, "{mode:o}");
    let _ = std::fs::remove_dir_all(&outbox);
}
#[test]
fn defect_blank_outbox_and_env_default() {
    let (h, _outbox) = setup("blank");
    // Blank outbox configuration reached the write-root gate as a
    // misleading denial instead of naming the misconfiguration.
    for blank in ["", "   "] {
        let e = send(&h, blank, json!({"channel":"c","title":"T","body":"B"})).unwrap_err();
        assert!(e.message.contains("outbox"), "{blank:?} -> {}", e.message);
    }
    // Empty NOTIFY_OUTBOX was taken literally as the outbox path.
    std::env::set_var("NOTIFY_OUTBOX", "");
    let d = ref_notify::default_outbox();
    std::env::remove_var("NOTIFY_OUTBOX");
    assert!(
        !d.trim().is_empty() && d.contains("organelle-notify-outbox"),
        "{d:?}"
    );
}
#[test]
fn defect_manifest_schema_handler_alignment() {
    let m = ref_notify::organelle_with_outbox("/tmp/x".into()).manifest();
    let mj = serde_json::to_value(&m).unwrap();
    let c = &mj["contracts"][0];
    assert_eq!(c["mutation_class"], json!("external_effect"));
    assert_eq!(c["input_schema"]["additionalProperties"], json!(false));
    // Handler requires canonical channel/title; schema said nothing.
    let ch = &c["input_schema"]["properties"]["channel"];
    assert!(
        ch["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "{ch}"
    );
    let ti = &c["input_schema"]["properties"]["title"];
    assert!(
        ti["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "{ti}"
    );
}
