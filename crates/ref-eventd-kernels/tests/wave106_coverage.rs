//! Wave106 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_eventd_kernels::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-eventd-kernels"))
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
    let o = handle_op("debounce_sim", &json!({"events_ms":[0]})).unwrap();
    assert_eq!(o["fires_ms"], json!([11000]));
    let o = handle_op("ledger_chunk", &json!({"data":"a\nb\n","path":"p"})).unwrap();
    assert_eq!(o["fired"][0]["source_key"], json!("ledger:p:0"));
    let o = handle_op("effective", &json!({})).unwrap();
    assert_eq!(o["debounce_secs"], json!(10));
    assert_eq!(o["every_secs"], json!(30));
    let o = handle_op(
        "ignore_filter",
        &json!({"paths":["x/target/y"],"ignore_dirs":["target"]}),
    )
    .unwrap();
    assert_eq!(o["skip"], json!(true));
}
#[test]
fn error_echoes_bounded_and_masked_wave106() {
    echo_bundle("effective", json!({}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave106() {
    manifest_file_current("eventd-kernels.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["events_ms"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        c[0].input_schema["properties"]["debounce_secs"]["default"],
        json!(10)
    );
    assert_eq!(
        c[1].input_schema["properties"]["offset"]["default"],
        json!(0)
    );
    assert_eq!(
        c[2].input_schema["properties"]["fire_on_exit"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        c[2].input_schema["properties"]["emit_kind"]["default"],
        json!("watch.fired")
    );
    assert_eq!(
        c[3].input_schema["properties"]["paths"]["items"]["minLength"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave106() {
    binary_bundle(br#"{"op":"effective","input":{}}"#, "effective");
}
#[test]
fn canonical_identity_wave106() {
    // ident_ok rejected control but not invisible/bidi: lookalike paths
    // and patterns were distinct identities evading the ignore filter.
    for bad in ["a\u{200b}", "a\u{202e}b", "a\u{2060}b"] {
        assert!(
            handle_op("ignore_filter", &json!({"paths":[bad],"ignore_dirs":[]})).is_err(),
            "lookalike path accepted: {bad:?}"
        );
        assert!(
            handle_op("ledger_chunk", &json!({"data":"x\n","pattern":bad})).is_err(),
            "lookalike pattern accepted: {bad:?}"
        );
    }
}
#[test]
fn total_identity_text_budget_wave106() {
    // List count was capped, total text was not: 3000 x ~3900-byte paths
    // were cloned by str_list before any identity check, no total bound.
    let p = "a".repeat(3900);
    let paths: Vec<serde_json::Value> = (0..3000).map(|_| json!(p)).collect();
    let e = handle_op("ignore_filter", &json!({"paths":paths,"ignore_dirs":[]})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
