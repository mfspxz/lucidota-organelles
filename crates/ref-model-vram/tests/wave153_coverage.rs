//! Wave153 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_model_vram::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-model-vram"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn invisible_echo(good_op: &str, good: serde_json::Value) {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&bad, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = good.clone();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(good_op, &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
fn non_object(op: &str) {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op(op, &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}
fn manifest_check(needles: &[&str]) {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn dup_check(valid: &str, dup_input: &str) {
    let p = [
        "{\"op\":\"",
        valid,
        "\",\"\\u006fp\":\"",
        valid,
        "\",\"input\":{}}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(dup_input.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

fn valid() -> serde_json::Value {
    json!({"payload":{}})
}
#[test]
fn valid_semantics_preserved_wave153() {
    let v = handle_op("plan", &valid()).unwrap();
    assert_eq!(v["decision"], json!("allow"));
    assert_eq!(v["estimated_resident_mb"], json!(1800));
    assert_eq!(v["headroom_after_attached_mb"], json!(1528));
    assert_eq!(
        handle_op("token_ceiling", &valid()).unwrap()["ceiling"],
        json!(512)
    );
    assert_eq!(
        handle_op("select_adapters", &json!({"payload":{},"manifests":[]})).unwrap()["adapters"],
        json!([])
    );
    let v = handle_op(
        "dual_engine",
        &json!({"payload":{"budget_vram_mb":4096,"gpu_total_mb":8192}}),
    )
    .unwrap();
    assert_eq!(v["budget_mb"], json!(4096));
    assert_eq!(v["adapter_headroom_mb"], json!(1134));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("plan", valid());
    has(
        &msg("plan", &json!({"payload":{"model_id":"a\u{e0100}"}})),
        "model_id",
        "invisible",
    );
    has(
        &msg(
            "select_adapters",
            &json!({"payload":{},"manifests":[{"adapter_id":"a\u{3164}"}]}),
        ),
        "adapter_id",
        "invisible",
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("plan", &json!({})), "payload", "missing");
    has(&msg("plan", &json!({"payload":null})), "payload", "null");
    has(&msg("plan", &json!({"payload":[]})), "payload", "array");
    has(
        &msg("plan", &json!({"payload":{},"state":null})),
        "state",
        "null",
    );
    has(
        &msg("plan", &json!({"payload":{},"manifests":null})),
        "manifests",
        "null",
    );
    has(
        &msg("plan", &json!({"payload":{"budget_vram_mb":null}})),
        "budget_vram_mb",
        "null",
    );
    has(
        &msg("plan", &json!({"payload":{"budget_vram_mb":1.5}})),
        "budget_vram_mb",
        "number",
    );
    has(
        &msg("plan", &json!({"payload":{"model_id":null}})),
        "model_id",
        "null",
    );
    has(
        &msg("plan", &json!({"payload":{"embedding_requested":null}})),
        "embedding_requested",
        "null",
    );
    has(
        &msg("select_adapters", &json!({"payload":{}})),
        "manifests",
        "missing",
    );
    has(
        &msg("select_adapters", &json!({"payload":{},"manifests":[null]})),
        "manifests[0]",
        "null",
    );
    has(
        &msg("select_adapters", &json!({"payload":{},"manifests":[{}]})),
        "adapter_id",
        "missing",
    );
    has(
        &msg(
            "select_adapters",
            &json!({"payload":{},"manifests":[{"adapter_id":null}]}),
        ),
        "adapter_id",
        "null",
    );
    has(
        &msg(
            "select_adapters",
            &json!({"payload":{},"manifests":[
        {"adapter_id":"a","expected_vram_mb":null}]}),
        ),
        "expected_vram_mb",
        "null",
    );
}
#[test]
fn non_object_and_core_dual_budget_not_capped() {
    non_object("plan");
    // Explicit budget >4096 silently capped to 4096 when gpu_total absent.
    let v = handle_op("dual_engine", &json!({"payload":{"budget_vram_mb":8192}})).unwrap();
    assert_eq!(v["budget_mb"], json!(8192));
    assert_eq!(v["decision"], json!("allow"));
    assert_eq!(v["adapter_headroom_mb"], json!(5230));
    let v = handle_op(
        "dual_engine",
        &json!({"payload":{"budget_vram_mb":8192,"gpu_total_mb":4096}}),
    )
    .unwrap();
    assert_eq!(v["budget_mb"], json!(4096));
    let v = handle_op("dual_engine", &json!({"payload":{"budget_vram_mb":2000}})).unwrap();
    assert_eq!(v["decision"], json!("defer"));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "payload object required",
        "budget_vram_mb integer MB in [0, 1000000000000]",
        "adapter_id non-blank unpadded <=4096 no invisible/control",
        "dual_engine budget capped only by gpu_total_mb",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "plan",
        r#"{"op":"plan","input":{"payload":{},"payload":{}}}"#,
    );
}
