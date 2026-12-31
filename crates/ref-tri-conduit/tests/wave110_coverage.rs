use ref_tri_conduit::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-tri-conduit"))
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

#[test]
fn valid_semantics_preserved_wave110() {
    let o = handle_op(
        "signal_scores",
        &json!({"data_text":"ab","status_code":200,
        "mime":"application/json","keyword_hits":2,"structural_links":3}),
    )
    .unwrap();
    assert!((o["signal"].as_f64().unwrap() - 0.6633102048111352).abs() < 1e-9);
    assert!((o["byte_entropy"].as_f64().unwrap() - 0.125).abs() < 1e-9);
    assert_eq!(o["size"], json!(2));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave110() {
    manifest_file_current("tri-conduit.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["status_code"]["minimum"],
        json!(100)
    );
    assert_eq!(
        c[0].input_schema["properties"]["status_code"]["maximum"],
        json!(599)
    );
    assert_eq!(
        c[0].input_schema["properties"]["data_bytes"]["items"]["maximum"],
        json!(255)
    );
    assert_eq!(
        c[0].input_schema["properties"]["mime"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["range_r"]["default"],
        json!(1.0)
    );
    assert_eq!(
        c[2].input_schema["properties"]["max_bytes"]["default"],
        json!(1500000)
    );
    assert_eq!(
        c[2].input_schema["properties"]["standby_temperature"]["default"],
        json!(0.35)
    );
}
#[test]
fn binary_surface_bounded_wave110() {
    binary_bundle(br#"{"op":"signal_scores","input":{"data_text":"ab","status_code":200,"mime":"application/json"}}"#, "signal_scores");
}
#[test]
fn mime_and_status_identity_wave110() {
    for bad in [
        "text/html\u{202e}",
        "text/html\u{0085}",
        " text/html",
        "",
        "  ",
    ] {
        assert!(
            handle_op("signal_scores", &json!({"mime":bad})).is_err(),
            "{bad:?} mime accepted"
        );
    }
    for bad in [0, 99, 600, 99999, -1] {
        assert!(
            handle_op("signal_scores", &json!({"status_code":bad})).is_err(),
            "{bad} status accepted"
        );
    }
}
#[test]
fn entropy_over_full_payload_wave110() {
    // Entropy covered only the first 8192 bytes: uniform prefix reported
    // 1.0 however skewed the rest of the payload was.
    let mut data: Vec<i64> = (0..8192).map(|i| (i % 256) as i64).collect();
    data.extend(vec![0i64; 8192]);
    let o = handle_op("signal_scores", &json!({"data_bytes":data})).unwrap();
    let h = o["byte_entropy"].as_f64().unwrap();
    assert!(h < 0.99, "entropy {h} ignores second half");
    assert_eq!(o["size"], json!(16384));
}
#[test]
fn decide_parameter_bounds_wave110() {
    // Negative standby temperature accepted on burst/recover paths
    // (only finiteness was validated); tie_threshold > 1 splits always.
    assert!(handle_op(
        "decide",
        &json!({"observations":100,
        "standby_temperature":-1.0})
    )
    .is_err());
    assert!(handle_op(
        "decide",
        &json!({"observations":100,
        "tie_threshold":2.0})
    )
    .is_err());
}
