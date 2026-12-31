use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-nt-w90-{tag}-{}", std::process::id()));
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
        json!({"channel":"ops","title":"Hi","body":"B"}),
    )
    .unwrap();
    assert_eq!(out["queued"], json!(true));
    assert!(out.get("sent").is_none());
    let _ = std::fs::remove_dir_all(&outbox);
}
#[test]
fn unknown_op_echo_bounded_masked() {
    let (h, outbox) = setup("op");
    let op = format!("{}\nINJECT", "x".repeat(5000));
    let e = ref_notify::organelle_with_outbox(outbox.clone())
        .handle(&CallContext::new("t", vec![]), &*h, &op, json!({}))
        .unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\n'));
}
#[test]
fn unknown_field_echo_bounded_masked() {
    let (h, outbox) = setup("field");
    let mut input = json!({"channel":"c","title":"T","body":"B"});
    input
        .as_object_mut()
        .unwrap()
        .insert(format!("{}\u{7}", "k".repeat(5000)), json!(1));
    let e = send(&h, &outbox, input).unwrap_err();
    assert!(e.message.len() < 200, "{}", e.message.len());
    assert!(!e.message.contains('\u{7}'));
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn invisible_format_padding_rejected() {
    let (h, outbox) = setup("invisible");
    for input in [
        json!({"channel":"\u{feff}ops","title":"T","body":"B"}),
        json!({"channel":"ops\u{200b}","title":"T","body":"B"}),
        json!({"channel":"c","title":"\u{202e}Hi","body":"B"}),
        json!({"channel":"c","title":"Hi\u{00ad}","body":"B"}),
        json!({"channel":"c\u{2060}","title":"T","body":"B"}),
    ] {
        assert!(send(&h, &outbox, input.clone()).is_err(), "{input}");
    }
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn length_limits_are_chars_matching_schema() {
    // Schema maxLength counts characters; handler counted bytes and
    // rejected schema-valid multibyte input at the boundary.
    let (h, outbox) = setup("chars");
    let out = send(
        &h,
        &outbox,
        json!({
            "channel": "é".repeat(256), "title": "é".repeat(4096), "body": "é".repeat(100_000)
        }),
    )
    .unwrap();
    assert_eq!(out["queued"], json!(true));
    // One char over still rejects.
    assert!(send(
        &h,
        &outbox,
        json!({"channel":"é".repeat(257),"title":"T","body":"B"})
    )
    .is_err());
    let _ = std::fs::remove_dir_all(&outbox);
}
#[test]
#[cfg(unix)]
fn queued_file_not_world_readable() {
    use std::os::unix::fs::PermissionsExt;
    let (h, outbox) = setup("mode");
    let out = send(
        &h,
        &outbox,
        json!({"channel":"c","title":"T","body":"secret-ish"}),
    )
    .unwrap();
    let mode = std::fs::metadata(out["outbox_path"].as_str().unwrap())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    let _ = std::fs::remove_dir_all(&outbox);
}
