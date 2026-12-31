//! Wave102 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_workshare::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-workshare"))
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
fn valid_semantics_preserved_wave102() {
    let o = handle_op("savings", &json!({"total_units":1000})).unwrap();
    assert_eq!(o["planned_llm_units"], json!(100.0));
    assert_eq!(o["deterministic_units"], json!(900.0));
    assert_eq!(o["token_savings_pct"], json!(90.0));
    let a = handle_op("allocate", &json!({"total_units":1000,"groups":["a","b"]})).unwrap();
    assert_eq!(a["lanes"][0]["llm_units"], json!(50.0));
}

#[test]
fn error_echoes_bounded_and_masked_wave102() {
    echo_bundle("allocate", json!({"total_units":10}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave102() {
    manifest_file_current("workshare.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["groups"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["groups"]["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[1].input_schema["properties"]["groups"]["maxItems"],
        json!(100000)
    );
}

#[test]
fn binary_surface_bounded_wave102() {
    binary_bundle(
        br#"{"op":"savings","input":{"total_units":100}}"#,
        "savings",
    );
}

#[test]
fn canonical_group_identity_wave102() {
    // Group names were unpadded/colon-free only: a bidi/invisible
    // lookalike was a distinct lane beside the plain name.
    for groups in [
        json!(["a", "a\u{202e}"]),
        json!(["\u{200b}"]),
        json!(["a\u{2060}"]),
    ] {
        assert!(
            handle_op("allocate", &json!({"total_units":100,"groups":groups})).is_err(),
            "lookalike group accepted"
        );
    }
}

#[test]
fn total_group_text_budget_before_clone_wave102() {
    // Group count was capped, group text was not: 3000 x ~4000-byte
    // names cloned into lanes/jzloads/output whole.
    let groups: Vec<String> = (0..3000)
        .map(|i| format!("g{i:04}{}", "x".repeat(3990)))
        .collect();
    let e = handle_op("allocate", &json!({"total_units":100,"groups":groups})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
