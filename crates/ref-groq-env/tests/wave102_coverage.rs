//! Wave102 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_groq_env::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-groq-env"))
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
    let o = handle_op(
        "parse",
        &json!({"existing":{"GROQ_MODEL":"keep","OTHER":"x"},
        "texts":["GROQ_API_KEY=k1\nGROQ_MODEL=other"]}),
    )
    .unwrap();
    assert_eq!(o["env"]["GROQ_API_KEY"], json!("k1"));
    assert_eq!(o["env"]["GROQ_MODEL"], json!("keep"));
    assert_eq!(o["env"]["OTHER"], json!("x"));
    let p = handle_op("paths", &json!({"home":"/home/fake"})).unwrap();
    assert_eq!(
        p["env_paths"],
        json!(["/home/fake/.config/lucidota/secrets.env"])
    );
    let k = handle_op("key_file", &json!({"existing":{},"text":"  abc  "})).unwrap();
    assert_eq!(k["env"]["GROQ_API_KEY"], json!("abc"));
}

#[test]
fn error_echoes_bounded_and_masked_wave102() {
    echo_bundle("paths", json!({"home":"/h"}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave102() {
    manifest_file_current("groq-env.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["existing"]["additionalProperties"]["type"],
        json!("string")
    );
    assert_eq!(
        c[1].input_schema["properties"]["home"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["home"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[2].input_schema["properties"]["text"]["minLength"],
        json!(1)
    );
}

#[test]
fn binary_surface_bounded_wave102() {
    binary_bundle(br#"{"op":"paths","input":{"home":"/h"}}"#, "paths");
}

#[test]
fn texts_and_existing_total_budget_before_clone_wave102() {
    // texts were cloned whole before the count cap, so a mistyped
    // element masked the cap; per-text caps had no total budget.
    let mut texts = vec![json!(42)];
    texts.resize(100_001, json!("GROQ_MODEL=m"));
    let e = handle_op("parse", &json!({"existing":{},"texts":texts})).unwrap_err();
    assert!(e.message.contains("texts exceeds"), "{}", e.message);
    let big = format!("GROQ_MODEL={}", "x".repeat(999_989));
    let e = handle_op("parse", &json!({"existing":{},"texts":vec![big; 11]})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
    // existing was cloned/echoed whole with unbounded value text.
    let e = handle_op(
        "parse",
        &json!({"existing":{"K":"x".repeat(10_000_001)},"texts":[]}),
    )
    .unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}

#[test]
fn paths_canonical_identity_wave102() {
    // Path fields were non-empty/unpadded only: bidi/invisible
    // lookalikes and unbounded paths passed into env_paths.
    for v in [
        json!({"home":"/home/\u{202e}evil"}),
        json!({"secret_env":"/run/\u{200b}fake.env"}),
        json!({"home": "x".repeat(4097)}),
        json!({"secret_env":"/s","load_dotenv":"1","root":"/re\u{202e}po"}),
    ] {
        assert!(
            handle_op("paths", &v).is_err(),
            "lookalike path accepted: {v}"
        );
    }
}
