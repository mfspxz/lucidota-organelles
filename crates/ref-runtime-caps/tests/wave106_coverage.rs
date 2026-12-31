//! Wave106 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_runtime_caps::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-runtime-caps"))
        .args(args)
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
fn binary_bundle(valid_env: &[u8], op: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid_env);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let missing = format!(r#"{{"op":"{op}"}}"#);
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(&["--bogus"], valid_env);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, _out, _e) = run_bin(&[], valid_env);
    assert!(ok, "valid envelope refused");
}
fn echo_bundle(op: &str, mut v: serde_json::Value) {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    v[big] = json!(1);
    let e = handle_op(op, &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}
fn manifest_file_current(file: &str) {
    let path = format!("{}/manifests/{file}", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn valid_semantics_preserved_wave106() {
    assert_eq!(
        handle_op("constants", &json!({})).unwrap()["MAX_TEXT_CHARS"],
        json!(20000)
    );
    assert_eq!(
        handle_op("clamp_int", &json!({"x":5,"lo":0,"hi":10,"name":"n"})).unwrap()["value"],
        json!(5)
    );
    assert_eq!(
        handle_op("cap_text", &json!({"s":"hello","limit":2})).unwrap()["text"],
        json!("he")
    );
    assert_eq!(
        handle_op("bounded_payload", &json!({"payload":{"b":1,"a":2}})).unwrap()["text"],
        json!("{\"a\": 2, \"b\": 1}")
    );
    assert_eq!(
        handle_op("array_budget", &json!({"sizes":[3,4]})).unwrap()["total"],
        json!(7)
    );
}
#[test]
fn error_echoes_bounded_and_masked_wave106() {
    // clamp_int echoed the caller name (up to 4096 chars) into errors.
    let name = "x".repeat(3900);
    let e = handle_op("clamp_int", &json!({"x":11,"lo":0,"hi":10,"name":name})).unwrap_err();
    assert!(
        e.message.len() <= 200,
        "name echo unbounded: {}",
        e.message.len()
    );
    echo_bundle("constants", json!({}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave106() {
    manifest_file_current("runtime-caps.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[1].input_schema["properties"]["name"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["limit"]["default"],
        json!(20000)
    );
    // s accepts null in the handler, so no type keyword (labelled).
    assert!(c[2].input_schema["properties"]["s"].get("type").is_none());
    assert_eq!(
        c[3].input_schema["properties"]["max_chars"]["default"],
        json!(8000)
    );
    assert_eq!(
        c[4].input_schema["properties"]["max_elems"]["default"],
        json!(2000000)
    );
}
#[test]
fn binary_surface_bounded_wave106() {
    binary_bundle(br#"{"op":"constants","input":{}}"#, "constants");
}
#[test]
fn canonical_name_identity_wave106() {
    // ident rejected control but not invisible/bidi lookalikes.
    for bad in ["a\u{200b}", "a\u{202e}b", "a\u{2060}b"] {
        assert!(
            handle_op("clamp_int", &json!({"x":1,"lo":0,"hi":2,"name":bad})).is_err(),
            "lookalike name accepted: {bad:?}"
        );
    }
}
#[test]
fn python_falsy_and_int_parity_wave106() {
    // Python `payload or {}` treats numeric zero as falsy; the falsy
    // list missed 0/0.0. Python ints are arbitrary precision: a u64
    // clamp bound/value beyond i64 was rejected outright.
    for zero in [json!(0), json!(0.0)] {
        assert_eq!(
            handle_op("bounded_payload", &json!({"payload":zero})).unwrap()["text"],
            json!("{}")
        );
    }
    let big = 9_223_372_036_854_775_808u64; // 2^63
    let o = handle_op(
        "clamp_int",
        &json!({"x":big,"lo":0,"hi":u64::MAX,"name":"n"}),
    )
    .unwrap();
    assert_eq!(o["value"], json!(big));
}
