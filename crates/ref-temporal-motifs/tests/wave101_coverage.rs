//! Wave101 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_temporal_motifs::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-temporal-motifs"))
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
fn valid_semantics_preserved_wave101() {
    let out = handle_op(
        "sessionize",
        &json!({"events":[{"t":0,"type":"a","extra":1},{"t":1801,"type":"b"}]}),
    )
    .unwrap();
    assert_eq!(out["sizes"], json!([1, 1]));
    assert_eq!(
        out["sessions"][0][0]["extra"], 1,
        "event passthrough preserved"
    );
    let b = handle_op(
        "bursts",
        &json!({"events":[{"type":"a"},{"type":"a"},{"type":"b"}]}),
    )
    .unwrap();
    assert_eq!(b["bursts"][0]["key"], "a");
}
#[test]
fn error_echoes_bounded_and_masked_wave101() {
    echo_bundle("bursts", json!({"events":[]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave101() {
    manifest_file_current("temporal-motifs.v1.json");
    let c = manifest().contracts;
    // Sessionize events were bare objects in schema; handler requires
    // a numeric t. Key was length-capped above only, never below.
    assert_eq!(
        c[0].input_schema["properties"]["events"]["items"]["required"],
        json!(["t"])
    );
    assert_eq!(
        c[1].input_schema["properties"]["key"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["sessions"]["items"]["maxItems"],
        json!(100000)
    );
}
#[test]
fn binary_surface_bounded_wave101() {
    binary_bundle(
        br#"{"op":"bursts","input":{"events":[{"type":"a"}]}}"#,
        "bursts",
    );
}
#[test]
fn key_canonical_identity_wave101() {
    // Key names/values were non-blank/unpadded/<=4096 only:
    // invisible/bidi lookalikes counted as distinct keys beside the
    // plain value.
    for bad in ["a\u{200b}", "a\u{202e}b"] {
        assert!(
            handle_op("bursts", &json!({"events":[{"type":"a"},{"type":bad}]})).is_err(),
            "key value lookalike accepted"
        );
        assert!(
            handle_op(
                "motifs",
                &json!({"sessions":[[{"type":bad}],[{"type":"a"}]]})
            )
            .is_err(),
            "motif key lookalike accepted"
        );
    }
    // 4097-char value: already refused pre-fix by the old length cap;
    // pins the canonical cap against mutation (guard assertion inside
    // this defect test, not separately counted).
    let long = "k".repeat(4097);
    assert!(
        handle_op("bursts", &json!({"events":[{"type":long}]})).is_err(),
        "unbounded key value accepted"
    );
    let mut ev = serde_json::Map::new();
    ev.insert("type\u{200b}".into(), json!("a"));
    assert!(
        handle_op("bursts", &json!({"key":"type\u{200b}","events":[ev]})).is_err(),
        "key name lookalike accepted"
    );
}
#[test]
fn sessionize_passthrough_budget_wave101() {
    // Events pass through preserved (pinned) but were cloned whole
    // with no total size budget: 100000 events x unbounded extras.
    let big = "x".repeat(11_000_000);
    assert!(
        handle_op(
            "sessionize",
            &json!({"events":[{"t":0,"type":"a","blob":big}]})
        )
        .is_err(),
        "unbounded event passthrough accepted"
    );
}
