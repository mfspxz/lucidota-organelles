//! Wave105 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_repo_scanner::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-repo-scanner"))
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
fn valid_semantics_preserved_wave105() {
    assert_eq!(
        handle_op("defaults", &json!({})).unwrap()["default_window"],
        json!(12000)
    );
    let o = handle_op(
        "sliding_window",
        &json!({"text":"abcd","window":2,"step":2}),
    )
    .unwrap();
    assert_eq!(o["chunks"].as_array().unwrap().len(), 2);
    let o = handle_op(
        "skip_filter",
        &json!({"paths":["src/a.rs","x/y.pyc",".git/config"]}),
    )
    .unwrap();
    assert_eq!(o["kept"], json!(["src/a.rs"]));
    let o = handle_op(
        "char_to_file_line",
        &json!({"char_pos":5,"geometry":[
        {"file":"a.rs","char_start":0,"char_end":10,"line_count":2}]}),
    )
    .unwrap();
    assert_eq!(o["file"], json!("a.rs"));
}
#[test]
fn error_echoes_bounded_and_masked_wave105() {
    echo_bundle("defaults", json!({}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave105() {
    manifest_file_current("repo-scanner.v1.json");
    let c = manifest().contracts;
    let items = &c[1].input_schema["properties"]["geometry"]["items"];
    assert_eq!(items["additionalProperties"], json!(false));
    assert_eq!(items["properties"]["file"]["maxLength"], json!(4096));
    assert_eq!(
        items["required"],
        json!(["file", "char_start", "char_end", "line_count"])
    );
    assert_eq!(
        c[2].input_schema["properties"]["paths"]["items"]["maxLength"],
        json!(4096)
    );
}
#[test]
fn binary_surface_bounded_wave105() {
    binary_bundle(br#"{"op":"defaults","input":{}}"#, "defaults");
}
#[test]
fn canonical_path_identity_wave105() {
    // Paths/files rejected control but not invisible/bidi: a lookalike
    // evaded the skip filter / split one file in two.
    assert!(handle_op("skip_filter", &json!({"paths":["src/a\u{200b}.pyc"]})).is_err());
    assert!(handle_op("skip_filter", &json!({"paths":["src/\u{202e}a.rs"]})).is_err());
    let v = json!({"char_pos":0,"geometry":[
        {"file":"a\u{200b}.rs","char_start":0,"char_end":10,"line_count":1}]});
    assert!(handle_op("char_to_file_line", &v).is_err());
}
#[test]
fn total_path_text_budget_wave105() {
    // Path count and per-path chars were capped, total text was not:
    // 3000 x ~3900-byte paths were cloned/lowercased unbounded.
    let paths: Vec<String> = (0..3000)
        .map(|i| format!("src/{i}/{}.rs", "a".repeat(3900)))
        .collect();
    let e = handle_op("skip_filter", &json!({"paths":paths})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
