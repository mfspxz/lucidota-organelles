// Wave87: 14->20. 1 valid + 5 defect.
use organelle_host::{CallContext, Host};
use serde_json::json;
use std::sync::Arc;
fn setup(tag: &str) -> (Arc<Host>, String) {
    let mut p = std::env::temp_dir();
    p.push(format!(
        "organelle-la-w87-{tag}-{}.jsonl",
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
    let ctx = CallContext::new("w87", vec!["ledger.write".to_string()]);
    h.call(&ctx, "la", "append", input)
        .map(|o| o.output)
        .map_err(|e| e.reason)
}
#[test]
fn valid_semantics_preserved() {
    let (h, path) = setup("valid");
    let out = call(&h, json!({"entry":{"b":2,"a":1},"ledger_path":path})).unwrap();
    assert_eq!(out["duplicate"], json!(false));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "{\"a\":1,\"b\":2}\n"
    );
    // empty-string idempotency_key = no dedup (pre-existing)
    for _ in 0..2 {
        call(
            &h,
            json!({"entry":{"idempotency_key":""},"ledger_path":path}),
        )
        .unwrap();
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 3);
    let _ = std::fs::remove_file(&path);
}
#[test]
fn defect_manifest_schema_closed_entry_declared() {
    let m = serde_json::to_value(ref_ledger_append::organelle().manifest()).unwrap();
    let s = &m["contracts"][0]["input_schema"];
    assert_eq!(s["additionalProperties"], json!(false), "{s}");
    assert_eq!(s["required"], json!(["entry", "ledger_path"]));
    assert_eq!(s["properties"]["entry"]["type"], json!("object"), "{s}");
    assert_eq!(
        s["properties"]["ledger_path"]["maxLength"],
        json!(4096),
        "{s}"
    );
}
#[test]
fn defect_unknown_fields_and_entry_shape_rejected() {
    let (h, path) = setup("shape");
    for bad in [
        json!({"entry":{"x":1},"ledger_path":path,"extra":1}),
        json!({"entry":{"x":1},"ledger_path":path,"ledger_paht":path}),
        json!({"entry":"not-an-object","ledger_path":path}),
        json!({"entry":[1,2],"ledger_path":path}),
        json!({"entry":null,"ledger_path":path}),
        json!({"entry":42,"ledger_path":path}),
        json!({"ledger_path":path}),
        json!({"entry":{"x":1}}),
        json!({"entry":{"x":1},"ledger_path":123}),
        json!({"entry":{"x":1},"ledger_path":""}),
    ] {
        assert!(call(&h, bad.clone()).is_err(), "{bad}");
    }
    assert!(!std::path::Path::new(&path).exists(), "nothing appended");
}
#[test]
fn defect_idempotency_key_strict() {
    let (h, path) = setup("idem");
    for key in [
        json!(42),
        json!(true),
        json!({"k":1}),
        json!(["k"]),
        json!(" padded"),
        json!("padded "),
        json!("a\u{1}b"),
        json!("x".repeat(4097)),
    ] {
        let r = call(
            &h,
            json!({"entry":{"v":1,"idempotency_key":key},"ledger_path":path}),
        );
        assert!(r.is_err(), "key {key} -> {r:?}");
    }
    assert!(!std::path::Path::new(&path).exists(), "nothing appended");
}
#[test]
fn defect_entry_and_existing_line_budgets() {
    let (h, path) = setup("budget");
    let big = "a".repeat(1_000_001);
    assert!(call(&h, json!({"entry":{"data":big},"ledger_path":path})).is_err());
    // deeply nested entry: bounded depth, no recursive canonical blowup
    let mut deep = json!(1);
    for _ in 0..500 {
        deep = json!({"a":deep});
    }
    assert!(call(&h, json!({"entry":deep,"ledger_path":path})).is_err());
    assert!(!std::path::Path::new(&path).exists());
    // existing oversized line: fail closed on keyed append, bounded scan
    std::fs::write(&path, format!("{}\n", "x".repeat(2_000_000))).unwrap();
    let e = call(
        &h,
        json!({"entry":{"v":1,"idempotency_key":"k"},"ledger_path":path}),
    )
    .unwrap_err();
    assert!(e.contains("refusing append"), "{e}");
    let _ = std::fs::remove_file(&path);
}
#[test]
fn defect_unknown_op_echo_bounded() {
    let (h, path) = setup("echo");
    let ctx = CallContext::new("w87", vec!["ledger.write".to_string()]);
    let e = h
        .call(
            &ctx,
            "la",
            &"x".repeat(100_000),
            json!({"entry":{},"ledger_path":path}),
        )
        .unwrap_err();
    assert!(e.reason.len() < 1000, "echoed {} chars", e.reason.len());
}
