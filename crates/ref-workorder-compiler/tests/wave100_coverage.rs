//! Wave100 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_workorder_compiler::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-workorder-compiler"))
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

#[test]
fn valid_semantics_preserved_wave100() {
    let o = handle_op("compile", &json!({"workflows":[1,2,3],"batch_size":2})).unwrap();
    assert_eq!(o["batch_count"], json!(2));
    assert_eq!(o["generated_at"], json!(null), "null passthrough preserved");
    let o = handle_op(
        "latest",
        &json!({"candidates":[{"path":"a","mtime":1},{"path":"b","mtime":2}]}),
    )
    .unwrap();
    assert_eq!(o["path"], json!("b"));
}

#[test]
fn error_echoes_bounded_and_masked_wave100() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"workflows":[]});
    v[big.clone()] = json!(1);
    let e = handle_op("compile", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave100() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/workorder-compiler.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );

    let c = manifest().contracts;
    // Schema admitted empty candidates and empty path; handler refuses both.
    assert_eq!(
        c[1].input_schema["properties"]["candidates"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["candidates"]["items"]["properties"]["path"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["candidates"]["items"]["properties"]["path"]["maxLength"],
        json!(4096)
    );
}

#[test]
fn binary_surface_bounded_wave100() {
    binary_bundle(br#"{"op":"compile","input":{"workflows":[1]}}"#, "compile");
}
#[test]
fn candidate_path_canonical_identity_wave100() {
    for bad in ["a\u{200b}.json", "a\u{202e}.json", &"p".repeat(4097)] {
        assert!(
            handle_op("latest", &json!({"candidates":[{"path":bad,"mtime":1}]})).is_err(),
            "path lookalike accepted"
        );
    }
}
#[test]
fn workflows_passthrough_budget_wave100() {
    // Workflows cloned (and duplicated into batches) with no total size
    // budget; count cap alone allowed unbounded passthrough bytes.
    let big = "x".repeat(11_000_000);
    assert!(
        handle_op("compile", &json!({"workflows":[big]})).is_err(),
        "unbounded workflows accepted"
    );
}
