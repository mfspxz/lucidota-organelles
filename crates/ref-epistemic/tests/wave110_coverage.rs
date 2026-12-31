use ref_epistemic::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-epistemic"))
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
    let missing = ["{\"op\":\"", op, "\"}"].concat();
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

fn sha() -> String {
    "a".repeat(64)
}
#[test]
fn valid_semantics_preserved_wave110() {
    let o = handle_op(
        "filesystem_observation",
        &json!({"sha256":sha(),"path":"/x"}),
    )
    .unwrap();
    assert_eq!(o["label"], json!("FACT"));
    assert_eq!(o["confidence_bps"], json!(10000));
    assert_eq!(o["evidence_refs"][1], json!("path:/x"));
    let o = handle_op("normalize_flag", &json!({"value":" fact "})).unwrap();
    assert_eq!(o["label"], json!("FACT"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave110() {
    manifest_file_current("epistemic.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["label"]["enum"][0],
        json!("FACT")
    );
    assert_eq!(
        c[1].input_schema["properties"]["sha256"]["minLength"],
        json!(64)
    );
    assert_eq!(
        c[1].input_schema["properties"]["path"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["injection_detected"]["default"],
        json!(false)
    );
    assert_eq!(
        c[6].input_schema["properties"]["default"]["default"],
        json!("SURE_MAYBE")
    );
}
#[test]
fn binary_surface_bounded_wave110() {
    binary_bundle(
        br#"{"op":"normalize_flag","input":{"value":"FACT"}}"#,
        "normalize_flag",
    );
}
#[test]
fn identity_lookalikes_wave110() {
    for bad in ["fs\u{202e}x", "fs\u{feff}x", "fs\u{0085}x"] {
        assert!(
            handle_op(
                "certainty",
                &json!({"label":"FACT","confidence_bps":1,
            "authority_class":bad,"rationale":"r"})
            )
            .is_err(),
            "{bad:?} authority accepted"
        );
        assert!(
            handle_op(
                "filesystem_observation",
                &json!({"sha256":sha(),
            "path":format!("/x{bad}")})
            )
            .is_err(),
            "{bad:?} path accepted"
        );
    }
}
#[test]
fn refs_total_budget_before_clone_wave110() {
    // 3000 refs x 4096 chars were all cloned, then truncated to 32x256.
    let refs: Vec<String> = vec!["r".repeat(4096); 3000];
    let e = handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1,
        "authority_class":"fs","rationale":"r","evidence_refs":refs}),
    )
    .unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
#[test]
fn canonical_sha_calendar_and_ref_truncation_wave110() {
    // Uppercase digest echoed as a distinct identity.
    let o = handle_op(
        "filesystem_observation",
        &json!({"sha256":"A".repeat(64),"path":"/x"}),
    )
    .unwrap();
    assert_eq!(o["evidence_refs"][0], json!(format!("sha256:{}", sha())));
    // Impossible calendar timestamps accepted verbatim.
    for bad in [
        "2026-02-30T00:00:00Z",
        "2026-13-01",
        "not-a-date",
        "2026-01-01T25:00:00Z",
    ] {
        assert!(
            handle_op("contradiction", &json!({"generated_at":bad})).is_err(),
            "{bad} generated_at accepted"
        );
    }
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256":sha(),"path":"/x",
        "mtime_utc":"2026-02-30"})
    )
    .is_err());
    // Long path silently truncated to a 256-char evidence ref.
    let long = format!("/{}", "x".repeat(300));
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256":sha(),"path":long})
    )
    .is_err());
}
