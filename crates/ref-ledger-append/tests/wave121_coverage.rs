// Wave121: ref-ledger-append 20 -> 26. Composition: 1 valid + 4 defect + 1 guard.
use organelle_host::{CallContext, Host};
use serde_json::json;
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "organelle-la-w121-{tag}-{}.jsonl",
        std::process::id()
    ));
    let path = p.to_string_lossy().into_owned();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(format!("{path}.lock"));
    let h = Host::new();
    h.set_write_roots(vec![std::env::temp_dir()]).unwrap();
    h.register(ref_ledger_append::organelle()).unwrap();
    (h, path)
}
fn call(h: &Host, input: serde_json::Value) -> Result<serde_json::Value, String> {
    let ctx = CallContext::new("w121", vec!["ledger.write".to_string()]);
    h.call(&ctx, "la", "append", input)
        .map(|o| o.output)
        .map_err(|e| e.reason)
}

#[test]
fn valid_semantics_preserved_wave121() {
    let (h, path) = setup("valid");
    let out = call(
        &h,
        json!({"entry": {"v": 1, "idempotency_key": "k"}, "ledger_path": path}),
    )
    .unwrap();
    assert_eq!(out["duplicate"], json!(false));
    let dup = call(
        &h,
        json!({"entry": {"v": 1, "idempotency_key": "k"}, "ledger_path": path}),
    )
    .unwrap();
    assert_eq!(dup["duplicate"], json!(true));
    assert_eq!(dup["entry_hash"], out["entry_hash"]);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn defect_bidi_identity_and_echo_wave121() {
    let (h, path) = setup("bidi");
    for key in ["a\u{202e}b", "a\u{200b}b", "\u{feff}ab"] {
        let r = call(
            &h,
            json!({"entry": {"v": 1, "idempotency_key": key}, "ledger_path": path}),
        );
        assert!(r.is_err(), "key {key:?} accepted");
    }
    assert!(!std::path::Path::new(&path).exists(), "nothing appended");
    let ctx = CallContext::new("w121", vec!["ledger.write".to_string()]);
    let e = h
        .call(
            &ctx,
            "la",
            "append\u{202e}",
            json!({"entry": {}, "ledger_path": path}),
        )
        .unwrap_err();
    assert!(
        !e.reason.contains('\u{202e}'),
        "raw bidi echoed: {:?}",
        e.reason
    );
}

#[test]
fn defect_existing_line_shape_fails_closed_wave121() {
    // A corrupt existing line that is valid JSON but not an entry object
    // (or carries a mistyped idempotency_key) was skipped, so a keyed
    // append proceeded blind past a line that may have claimed the key.
    for (tag, seed) in [
        ("scalar", "42\n"),
        ("array", "[1,2]\n"),
        ("null", "null\n"),
        ("badkey", "{\"idempotency_key\":42,\"v\":1}\n"),
        ("boolkey", "{\"idempotency_key\":true,\"v\":1}\n"),
    ] {
        let (h, path) = setup(tag);
        std::fs::write(&path, seed).unwrap();
        let e = call(
            &h,
            json!({"entry": {"v": 1, "idempotency_key": "k"}, "ledger_path": path}),
        )
        .unwrap_err();
        assert!(e.contains("refusing append"), "{tag}: {e}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), seed);
        let _ = std::fs::remove_file(&path);
    }
}

#[test]
fn defect_lock_error_path_echo_bounded_wave121() {
    // Lock-open failure echoed the full approved path unbounded.
    let (h, path) = setup("lockecho");
    // Nested components (each <255) so the full path is long.
    let long_dir = "d".repeat(100);
    let mut dir = std::env::temp_dir();
    dir.push(format!("organelle-la-w121-long-{}", std::process::id()));
    dir.push(&long_dir);
    dir.push(&long_dir);
    dir.push(&long_dir);
    std::fs::create_dir_all(&dir).unwrap();
    let ledger = dir.join("ledger.jsonl");
    // Sidecar path is a directory: open fails.
    std::fs::create_dir_all(format!("{}.lock", ledger.display())).unwrap();
    let e = call(
        &h,
        json!({"entry": {"v": 1}, "ledger_path": ledger.to_string_lossy()}),
    )
    .unwrap_err();
    assert!(e.len() < 300, "echoed {} chars: {e}", e.len());
    assert!(!e.contains(&long_dir), "full path echoed: {e}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn defect_manifest_entry_idempotency_declared_wave121() {
    let m = serde_json::to_value(ref_ledger_append::organelle().manifest()).unwrap();
    let entry = &m["contracts"][0]["input_schema"]["properties"]["entry"];
    assert_eq!(
        entry["properties"]["idempotency_key"]["type"],
        json!("string"),
        "{entry}"
    );
    assert_eq!(
        entry["properties"]["idempotency_key"]["maxLength"],
        json!(4096),
        "{entry}"
    );
}

#[test]
fn guard_blank_line_and_empty_key_tolerated_wave121() {
    // Pinned tolerance: blank lines in an existing ledger and the
    // empty-string idempotency_key (no dedup) keep working.
    let (h, path) = setup("blank");
    std::fs::write(&path, "\n{\"v\":0}\n\n").unwrap();
    let out = call(
        &h,
        json!({"entry": {"v": 1, "idempotency_key": "k"}, "ledger_path": path}),
    )
    .unwrap();
    assert_eq!(out["duplicate"], json!(false));
    for _ in 0..2 {
        call(
            &h,
            json!({"entry": {"idempotency_key": ""}, "ledger_path": path}),
        )
        .unwrap();
    }
    let _ = std::fs::remove_file(&path);
}
