//! Wave107 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_groq_delegate::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-groq-delegate"))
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
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(
        !run_bin(&["--bogus"], valid_env).0,
        "unknown CLI arg ignored"
    );
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid_env).0, "valid envelope refused");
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

#[test]
fn valid_semantics_preserved_wave107() {
    let o = handle_op("sha", &json!({"text":"abc"})).unwrap();
    assert_eq!(
        o["sha256"],
        json!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    let o = handle_op(
        "prompt",
        &json!({"kind":"audit","ontology":{"a":1},"task":"t","files":["a.rs"]}),
    )
    .unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("FILES: a.rs"));
    let o = handle_op(
        "parse_result",
        &json!({"stdout":"RECEIPT_PATH=/tmp/r.json\n"}),
    )
    .unwrap();
    assert_eq!(o["subreceipt_path"], json!("/tmp/r.json"));
}
#[test]
fn error_echoes_bounded_and_masked_wave107() {
    echo_bundle("sha", json!({"text":"x"}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave107() {
    manifest_file_current("groq-delegate.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["task"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["kind"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["files"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["text"]["maxLength"],
        json!(1000000)
    );
    assert_eq!(
        c[2].input_schema["properties"]["stdout"]["maxLength"],
        json!(1000000)
    );
}
#[test]
fn binary_surface_bounded_wave107() {
    binary_bundle(br#"{"op":"sha","input":{"text":"abc"}}"#, "sha");
}
#[test]
fn canonical_kind_and_files_wave107() {
    // kind/files rejected control but not invisible/bidi lookalikes.
    for v in [
        json!({"kind":"audit\u{200b}","ontology":{},"task":"t"}),
        json!({"kind":"audit","ontology":{},"task":"t","files":["a\u{202e}.rs"]}),
        json!({"kind":"audit","ontology":{},"task":"t","files":["a\u{0007}.rs"]}),
    ] {
        assert!(handle_op("prompt", &v).is_err(), "lookalike accepted: {v}");
    }
}
#[test]
fn receipt_path_canonical_bounded_wave107() {
    // Receipt paths were echoed unbounded with bidi/control intact.
    let big = format!("RECEIPT_PATH=/tmp/{}\n", "x".repeat(5000));
    assert!(handle_op("parse_result", &json!({"stdout":big})).is_err());
    assert!(handle_op(
        "parse_result",
        &json!({"stdout":"RECEIPT_PATH=/tmp/\u{202e}r.json\n"})
    )
    .is_err());
    assert!(handle_op(
        "parse_result",
        &json!({"stdout":"{\"receipt_path\":\"/tmp/\u{200b}r.json\"}"})
    )
    .is_err());
}
