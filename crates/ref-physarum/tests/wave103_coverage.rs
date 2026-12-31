//! Wave103 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_physarum::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-physarum"))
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
fn valid_semantics_preserved_wave103() {
    let o = handle_op(
        "flux",
        &json!({"conductance":2,"edge_length":4,"pressure_a":10,"pressure_b":2}),
    )
    .unwrap();
    assert_eq!(o["flux"], json!(4.0));
    let o = handle_op("update", &json!({"conductance":1,"q":2})).unwrap();
    assert!(
        (o["conductance"].as_f64().unwrap() - 2.95).abs() < 1e-12,
        "{o}"
    );
    let o = handle_op(
        "step",
        &json!({"conductance":1,"edge_length":2,"pressure_a":10,"pressure_b":2}),
    )
    .unwrap();
    assert_eq!(o["flux"], json!(4.0));
    assert!(
        (o["conductance"].as_f64().unwrap() - 4.95).abs() < 1e-12,
        "{o}"
    );
}

#[test]
fn error_echoes_bounded_and_masked_wave103() {
    echo_bundle(
        "flux",
        json!({"conductance":1,"edge_length":1,"pressure_a":1,"pressure_b":0}),
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave103() {
    manifest_file_current("physarum.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["eps"]["default"],
        json!(1e-12)
    );
    assert_eq!(
        c[1].input_schema["properties"]["decay"]["default"],
        json!(0.05)
    );
}

#[test]
fn binary_surface_bounded_wave103() {
    binary_bundle(br#"{"op":"flux","input":{"conductance":2,"edge_length":4,"pressure_a":10,"pressure_b":2}}"#, "flux");
}

#[test]
fn update_term_overflow_cancellation_wave103() {
    // gain/decay terms each overflowed to inf while their
    // difference is finite: inf-inf=NaN was reported not-finite.
    // dt*gain*|q| = dt*decay*c = 1.7e309, true result c = 1.7e308.
    let o = handle_op(
        "update",
        &json!({"conductance":1.7e308,"q":1.7e308,
        "dt":10,"gain":1,"decay":1}),
    )
    .unwrap();
    assert_eq!(o["conductance"], json!(1.7e308));
    // Genuine overflow still rejected.
    assert!(handle_op(
        "update",
        &json!({"conductance":1,"q":1.7e308,
        "dt":10,"gain":1,"decay":0})
    )
    .is_err());
}

#[test]
fn range_validation_not_masked_wave103() {
    // eps<=0 / dt<0 value errors were checked inside the compute
    // after conductance/length errors, so they were masked.
    let e = handle_op(
        "flux",
        &json!({"conductance":-1,"edge_length":1,
        "pressure_a":1,"pressure_b":0,"eps":-1}),
    )
    .unwrap_err();
    assert!(e.message.contains("eps"), "{}", e.message);
    let e = handle_op(
        "step",
        &json!({"conductance":-1,"edge_length":1,
        "pressure_a":1,"pressure_b":0,"dt":-1}),
    )
    .unwrap_err();
    assert!(e.message.contains("dt"), "{}", e.message);
}
