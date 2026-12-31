//! Wave107 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_poikilotherm::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-poikilotherm"))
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
    let o = handle_op("c_to_k", &json!({"celsius":25})).unwrap();
    assert!((o["kelvin"].as_f64().unwrap() - 298.15).abs() < 1e-9);
    let o = handle_op("rate", &json!({"temp_k":298.15})).unwrap();
    assert!((o["rate"].as_f64().unwrap() - 0.9451441438418893).abs() < 1e-9);
    let o = handle_op("activity", &json!({"temp_c":25})).unwrap();
    assert!((o["activity"].as_f64().unwrap() - 0.5848739540601776).abs() < 1e-9);
}
#[test]
fn error_echoes_bounded_and_masked_wave107() {
    echo_bundle("c_to_k", json!({"celsius":25}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave107() {
    manifest_file_current("poikilotherm.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["rho_25"]["default"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["t_low"]["default"],
        json!(283.15)
    );
    assert_eq!(
        c[0].input_schema["properties"]["r_cal"]["default"],
        json!(1.987)
    );
    assert_eq!(
        c[1].input_schema["properties"]["temp_c"]["minimum"],
        json!(-273.15)
    );
    assert_eq!(
        c[1].input_schema["properties"]["samples"]["default"],
        json!(141)
    );
    assert_eq!(
        c[2].input_schema["properties"]["celsius"]["minimum"],
        json!(-273.15)
    );
}
#[test]
fn binary_surface_bounded_wave107() {
    binary_bundle(br#"{"op":"c_to_k","input":{"celsius":25}}"#, "c_to_k");
}
#[test]
fn rate_denominator_overflow_not_zero_wave107() {
    // exp(b) overflowed the denominator to inf and the finite ratio
    // (~e^-91) was returned as exactly 0.
    let o = handle_op(
        "rate",
        &json!({"temp_k":298.15,"rho_25":1e308,
        "delta_h_activation":0,"delta_h_low":8940000}),
    )
    .unwrap();
    let r = o["rate"].as_f64().unwrap();
    assert!(r > 0.0 && r < 1e-30, "rate {r}");
    // exp(a) underflow: a ~ -800 with rho=1e308 is a finite ~e^-91 ratio.
    let o = handle_op(
        "rate",
        &json!({"temp_k":310,"rho_25":1e308,
        "delta_h_activation":-12400000}),
    )
    .unwrap();
    let r = o["rate"].as_f64().unwrap();
    assert!(r > 0.0 && r < 1e-30, "rate {r}");
}
#[test]
fn activity_absolute_zero_low_endpoint_wave107() {
    // t_low=0 with delta_h_low>0 makes b=+inf; the rescaled log-domain
    // fallback kept b_s=inf, produced NaN, and rejected a finite limit.
    let o = handle_op(
        "activity",
        &json!({"temp_c":25,"low_c":-273.15,"high_c":40,
        "samples":2,"rho_25":1e308,"delta_h_activation":1000000,"delta_h_low":45000}),
    )
    .unwrap();
    assert!(o["activity"].as_f64().unwrap().is_finite(), "{o}");
    assert!(o["rate"].as_f64().unwrap().is_finite(), "{o}");
}
