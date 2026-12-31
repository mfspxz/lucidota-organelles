//! Wave103 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_chelydrid::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-chelydrid"))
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
    let o = handle_op("pulse", &json!({"peak_force":10,"steps":5})).unwrap();
    assert_eq!(o["force_series"], json!([0.0, 5.0, 10.0, 5.0, 0.0]));
    let o = handle_op(
        "integrate",
        &json!({"force_series":[10],"dt":1,"m_head":1,"drag_cd":0}),
    )
    .unwrap();
    assert_eq!(
        o,
        json!({"velocity":10.0,"distance":10.0,"peak_velocity":10.0})
    );
    let o = handle_op(
        "burst",
        &json!({"work_value":2,"cost_drag":0,"urgency_force":10,"steps":5}),
    )
    .unwrap();
    assert!(
        (o["distance"].as_f64().unwrap() - 0.006).abs() < 1e-15,
        "{o}"
    );
    assert!((o["score"].as_f64().unwrap() - 0.012).abs() < 1e-15, "{o}");
}

#[test]
fn error_echoes_bounded_and_masked_wave103() {
    echo_bundle("pulse", json!({"peak_force":1,"steps":1}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave103() {
    manifest_file_current("chelydrid.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["drag_cd"]["default"],
        json!(0.3)
    );
    assert_eq!(
        c[2].input_schema["properties"]["steps"]["default"],
        json!(12)
    );
}

#[test]
fn binary_surface_bounded_wave103() {
    binary_bundle(
        br#"{"op":"pulse","input":{"peak_force":10,"steps":5}}"#,
        "pulse",
    );
}

#[test]
fn integrate_term_overflow_cancellation_wave103() {
    // Force and drag terms each overflowed in exponent space:
    // inf-inf=NaN increment, v=NaN.max(0)=0 silently, x=0.
    // True increment is 0: v stays 1.3e154, x = v*dt.
    // Exact powers of two: force term = drag term = 2^1023.
    let v0 = 2f64.powi(512);
    let o = handle_op(
        "integrate",
        &json!({"force_series":[2f64.powi(1023)],"dt":1,
        "m_head":1,"drag_cd":1,"fluid_density":1,"area":1,"v0":v0}),
    )
    .unwrap();
    let v = o["velocity"].as_f64().unwrap();
    let x = o["distance"].as_f64().unwrap();
    assert!((v / v0 - 1.0).abs() < 1e-12, "velocity {v} want {v0}");
    assert!((x / v0 - 1.0).abs() < 1e-12, "distance {x}");
}

#[test]
fn scalar_validation_not_masked_wave103() {
    // dt/m_head type errors were masked by force_series element
    // errors (f64_list ran first).
    let e = handle_op(
        "integrate",
        &json!({"force_series":["x"],"dt":"bad","m_head":1}),
    )
    .unwrap_err();
    assert!(e.message.contains("dt"), "{}", e.message);
    let e = handle_op(
        "integrate",
        &json!({"force_series":["x"],"dt":1,"m_head":"bad"}),
    )
    .unwrap_err();
    assert!(e.message.contains("m_head"), "{}", e.message);
}
