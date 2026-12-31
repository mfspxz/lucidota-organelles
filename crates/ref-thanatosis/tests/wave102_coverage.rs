//! Wave102 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_thanatosis::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-thanatosis"))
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
    let o = handle_op("cooling", &json!({"k":2,"t0":8,"alpha":0.5})).unwrap();
    assert_eq!(o["temperature"], json!(2.0));
    let o = handle_op("decide", &json!({"delta_e":0,"k":0,"seed":0})).unwrap();
    assert_eq!(o["accept"], json!(true));
    assert_eq!(o["probability"], json!(1.0));
    assert_eq!(o["dormant"], json!(false));
}

#[test]
fn error_echoes_bounded_and_masked_wave102() {
    echo_bundle("cooling", json!({"k":1}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave102() {
    manifest_file_current("thanatosis.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[2].input_schema["properties"]["seed"]["maximum"],
        json!(9223372036854775807i64)
    );
    assert_eq!(
        c[1].input_schema["properties"]["k"]["maximum"],
        json!(9223372036854775807i64)
    );
    assert_eq!(
        c[0].input_schema["properties"]["temperature"]["minimum"],
        json!(0)
    );
}

#[test]
fn binary_surface_bounded_wave102() {
    binary_bundle(br#"{"op":"cooling","input":{"k":1}}"#, "cooling");
}

#[test]
fn cooling_log_domain_underflow_wave102() {
    // alpha^k underflows to 0 at k=2000, so t0=1e308 gave 0
    // although the true temperature ~= 8.7e-295 is representable.
    let o = handle_op("cooling", &json!({"k":2000,"t0":1e308,"alpha":0.5})).unwrap();
    let t = o["temperature"].as_f64().unwrap();
    assert!(t > 1e-295 && t < 1e-293, "finite temperature lost: {t}");
    // Genuine underflow stays 0.
    let o = handle_op("cooling", &json!({"k":2000,"t0":1,"alpha":0.5})).unwrap();
    assert_eq!(o["temperature"], json!(0.0));
}

#[test]
fn decide_seed_not_masked_by_cooling_wave102() {
    // Seed was validated after cooling, so an invalid k/alpha
    // masked a mistyped seed.
    let e = handle_op("decide", &json!({"delta_e":0,"k":-1,"seed":"x"})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
    let e = handle_op("decide", &json!({"delta_e":0,"k":0,"alpha":2,"seed":"x"})).unwrap_err();
    assert!(e.message.contains("seed"), "{}", e.message);
}
