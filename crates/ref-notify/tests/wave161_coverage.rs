//! Wave161: ref-notify 28 -> 34. 1 guard + 5 defect (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::{json, Value};
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!("organelle-nt-w161-{tag}-{}", std::process::id()));
    let outbox = p.to_string_lossy().into_owned();
    let _ = std::fs::remove_dir_all(&outbox);
    let h = Host::new();
    h.set_write_roots(vec![std::env::temp_dir()]).unwrap();
    (h, outbox)
}
fn send(h: &Host, outbox: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    send_op(h, outbox, "send", input)
}
fn send_op(
    h: &Host,
    outbox: &str,
    op: &str,
    input: Value,
) -> Result<Value, organelle_host::OrganelleError> {
    ref_notify::organelle_with_outbox(outbox.to_string()).handle(
        &CallContext::new("t", vec!["notify.send".into()]),
        h,
        op,
        input,
    )
}
#[test]
fn valid_semantics_preserved_wave161() {
    let (h, outbox) = setup("valid");
    // Emoji joiner + variation selector in title, padded/newline body: content.
    let out = send(
        &h,
        &outbox,
        json!({"channel":"ops","title":"Hi \u{1f468}\u{200d}\u{1f469}\u{fe0f}","body":"  line1\nline2  "}),
    )
    .unwrap();
    assert_eq!(out["queued"], json!(true));
    assert!(out.get("sent").is_none());
    let stored: Value = serde_json::from_str(
        &std::fs::read_to_string(out["outbox_path"].as_str().unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(stored["body"], json!("  line1\nline2  "));
    let _ = std::fs::remove_dir_all(&outbox);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    let (h, outbox) = setup("invisible");
    for bad in ['\u{17b4}', '\u{2028}', '\u{206a}', '\u{e0100}', '\u{2800}'] {
        // Channel/title identities carrying extended invisibles were queued.
        for input in [
            json!({"channel":format!("ops{bad}x"),"title":"T","body":"B"}),
            json!({"channel":"ops","title":format!("T{bad}x"),"body":"B"}),
        ] {
            let e = send(&h, &outbox, input).unwrap_err();
            assert!(e.message.contains("canonical"), "{bad:?} {:?}", e.message);
        }
        let e = send_op(
            &h,
            &outbox,
            &format!("send{bad}{}", "x".repeat(200)),
            json!({"channel":"ops","title":"T","body":"B"}),
        )
        .unwrap_err();
        assert!(
            !e.message.contains(bad) && e.message.contains('\u{2026}'),
            "{bad:?} {:?}",
            e.message
        );
        let mut input = serde_json::Map::new();
        input.insert("channel".into(), json!("ops"));
        input.insert("title".into(), json!("T"));
        input.insert("body".into(), json!("B"));
        input.insert(format!("rcpt{bad}{}", "y".repeat(200)), json!(true));
        let e = send(&h, &outbox, Value::Object(input)).unwrap_err();
        assert!(
            !e.message.contains(bad)
                && e.message.contains('\u{2026}')
                && e.message.contains("boolean"),
            "{bad:?} {:?}",
            e.message
        );
    }
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn missing_null_mistyped_distinct() {
    let (h, outbox) = setup("fields");
    let m = send(&h, &outbox, json!({"title":"T","body":"B"}))
        .unwrap_err()
        .message;
    assert!(m.contains("channel") && m.contains("missing"), "{m}");
    for (v, word) in [
        (json!(null), "null"),
        (json!(42), "number"),
        (json!(true), "boolean"),
        (json!([]), "array"),
    ] {
        let m = send(&h, &outbox, json!({"channel":v,"title":"T","body":"B"}))
            .unwrap_err()
            .message;
        assert!(m.contains("channel") && m.contains(word), "{m} vs {word}");
    }
    let m = send(
        &h,
        &outbox,
        json!({"channel":"ops","title":null,"body":"B"}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("title") && m.contains("null"), "{m}");
    let m = send(
        &h,
        &outbox,
        json!({"channel":"ops","title":"T","body":null}),
    )
    .unwrap_err()
    .message;
    assert!(m.contains("body") && m.contains("null"), "{m}");
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn non_object_and_core_channel_title() {
    let (h, outbox) = setup("nonobject");
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let m = send(&h, &outbox, v).unwrap_err().message;
        assert!(m.contains(word), "{m} vs {word}");
    }
    for input in [
        json!({"channel":" ops","title":"T","body":"B"}),
        json!({"channel":"ops","title":"  ","body":"B"}),
        json!({"channel":"","title":"T","body":"B"}),
    ] {
        assert!(send(&h, &outbox, input).is_err());
    }
    assert!(!std::path::Path::new(&outbox).exists());
}
#[test]
fn defect_manifest_description() {
    let (h, outbox) = setup("manifest");
    let _ = h;
    let m = serde_json::to_value(ref_notify::organelle_with_outbox(outbox).manifest()).unwrap();
    let c = &m["contracts"][0];
    assert_eq!(c["mutation_class"], json!("external_effect"), "{c}");
    assert!(
        c["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "{c}"
    );
    assert!(
        m["description"]
            .as_str()
            .unwrap_or("")
            .contains("invisible"),
        "{m}"
    );
}
#[test]
fn defect_unknown_field_value_shape() {
    let (h, outbox) = setup("unknown");
    let e = send(
        &h,
        &outbox,
        json!({"channel":"ops","title":"T","body":"B","recipient":"x"}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("recipient") && e.message.contains("string"),
        "{:?}",
        e.message
    );
    let e = send(
        &h,
        &outbox,
        json!({"channel":"ops","title":"T","body":"B","priority":1}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("priority") && e.message.contains("number"),
        "{:?}",
        e.message
    );
}
