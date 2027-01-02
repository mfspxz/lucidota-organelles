//! Wave156 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use organelle_host::{CallContext, Host};
use serde_json::json;
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "organelle-la-w156-{tag}-{}.jsonl",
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
    let ctx = CallContext::new("w156", vec!["ledger.write".to_string()]);
    h.call(&ctx, "la", "append", input)
        .map(|o| o.output)
        .map_err(|e| e.reason)
}
/// Direct trait surface (validation errors before host schema layer).
fn direct(h: &Host, op: &str, input: serde_json::Value) -> Result<serde_json::Value, String> {
    let ctx = CallContext::new("w156", vec!["ledger.write".to_string()]);
    ref_ledger_append::organelle()
        .handle(&ctx, h, op, input)
        .map_err(|e| e.message)
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave156() {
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
    // Empty-string idempotency_key = no dedup (pinned); entry content is data.
    for _ in 0..2 {
        call(
            &h,
            json!({"entry": {"idempotency_key": "", "note": "x\u{e0100}"}, "ledger_path": path}),
        )
        .unwrap();
    }
    let _ = std::fs::remove_file(&path);
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    let (h, path) = setup("invisible");
    // Extended invisibles in the idempotency identity were accepted.
    for key in ["a\u{e0100}b", "a\u{3164}b", "a\u{2800}b", "\u{fe0f}ab"] {
        let r = call(
            &h,
            json!({"entry": {"v": 1, "idempotency_key": key}, "ledger_path": path}),
        );
        assert!(r.is_err(), "key {key:?} accepted");
    }
    assert!(!std::path::Path::new(&path).exists(), "nothing appended");
    // Unknown-op / unknown-field echoes sanitized with truncation marker.
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = direct(&h, &bad, json!({})).unwrap_err();
    assert!(
        !e.contains('\u{e0100}') && !e.contains('\u{3164}') && !e.contains('\u{2800}'),
        "leaked {e:?}"
    );
    assert!(e.contains('\u{2026}') && e.contains("unknown op"), "{e}");
    let mut v = json!({"entry": {}, "ledger_path": path});
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = direct(&h, "append", v).unwrap_err();
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}

#[test]
fn missing_null_mistyped_distinct() {
    let (h, path) = setup("fields");
    has(
        &direct(&h, "append", json!({"ledger_path": path})).unwrap_err(),
        "entry",
        "missing",
    );
    has(
        &direct(&h, "append", json!({"entry": null, "ledger_path": path})).unwrap_err(),
        "entry",
        "null",
    );
    has(
        &direct(&h, "append", json!({"entry": 42, "ledger_path": path})).unwrap_err(),
        "entry",
        "number",
    );
    has(
        &direct(&h, "append", json!({"entry": {}})).unwrap_err(),
        "ledger_path",
        "missing",
    );
    has(
        &direct(&h, "append", json!({"entry": {}, "ledger_path": null})).unwrap_err(),
        "ledger_path",
        "null",
    );
    has(
        &direct(&h, "append", json!({"entry": {}, "ledger_path": 123})).unwrap_err(),
        "ledger_path",
        "number",
    );
    has(
        &direct(
            &h,
            "append",
            json!({"entry": {"idempotency_key": null}, "ledger_path": path}),
        )
        .unwrap_err(),
        "idempotency_key",
        "null",
    );
    has(
        &direct(
            &h,
            "append",
            json!({"entry": {"idempotency_key": 42}, "ledger_path": path}),
        )
        .unwrap_err(),
        "idempotency_key",
        "number",
    );
}

#[test]
fn non_object_and_core_duplicate_key_ledger_line() {
    let (h, path) = setup("dupkey");
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = direct(&h, "append", v).unwrap_err();
        assert!(e.contains("object") && e.contains(word), "{word}: {e}");
    }
    // Core defect: an existing ledger line with duplicate JSON keys was
    // parsed last-wins, so the first idempotency_key claim was invisible
    // and a retry appended a second line instead of failing closed.
    let seed = "{\"idempotency_key\":\"a\",\"idempotency_key\":\"b\",\"v\":1}\n";
    std::fs::write(&path, seed).unwrap();
    let e = call(
        &h,
        json!({"entry": {"v": 1, "idempotency_key": "a"}, "ledger_path": path}),
    )
    .unwrap_err();
    has(&e, "refusing append", "duplicate");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), seed);
    // Nested duplicate keys are corrupt too.
    let (h2, path2) = setup("dupnested");
    let seed2 = "{\"x\":{\"a\":1,\"a\":2},\"idempotency_key\":\"k\"}\n";
    std::fs::write(&path2, seed2).unwrap();
    let e = call(
        &h2,
        json!({"entry": {"v": 1, "idempotency_key": "k"}, "ledger_path": path2}),
    )
    .unwrap_err();
    has(&e, "refusing append", "duplicate");
    assert_eq!(std::fs::read_to_string(&path2).unwrap(), seed2);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(&path2);
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(ref_ledger_append::organelle().manifest()).unwrap();
    assert_eq!(m["contracts"][0]["mutation_class"], json!("write"), "{m}");
    let s = m.to_string();
    for needle in ["invisible", "missing", "duplicate"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}

#[test]
fn ledger_path_identity_strict() {
    // No CLI surface (host capability path is the surface) — identity
    // strictness lands on ledger_path: extended invisibles were accepted
    // as a filename identity distinct from its visible twin.
    let (h, _path) = setup("pathid");
    let mut p = std::env::temp_dir();
    p.push(format!(
        "organelle-la-w156-pathid-{}\u{e0100}.jsonl",
        std::process::id()
    ));
    let bad_path = p.to_string_lossy().into_owned();
    let e = call(&h, json!({"entry": {"v": 1}, "ledger_path": bad_path})).unwrap_err();
    has(&e, "ledger_path", "invisible");
    assert!(!std::path::Path::new(&bad_path).exists(), "nothing written");
}
