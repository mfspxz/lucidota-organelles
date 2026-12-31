//! Wave105 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_capybara::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-capybara"))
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
    let o = handle_op("social", &json!({"x":[0.0],"g_best":[2.0],"r1":0.5})).unwrap();
    assert_eq!(o["x"], json!([1.0]));
    let o = handle_op("predator", &json!({"x":[2.0],"delta":1.0,"r2":1.0})).unwrap();
    assert_eq!(o["x"], json!([4.0]));
    let o = handle_op(
        "clamp",
        &json!({"x":[-5.0,0.5,9.0],"lower":0.0,"upper":1.0}),
    )
    .unwrap();
    assert_eq!(o["x"], json!([0.0, 0.5, 1.0]));
    assert_eq!(
        handle_op("evasion_delta", &json!({"t":0,"t_max":10})).unwrap()["delta"],
        json!(1.0)
    );
    let a = handle_op("social", &json!({"x":[0.0],"g_best":[1.0],"seed":42})).unwrap();
    let b = handle_op("social", &json!({"x":[0.0],"g_best":[1.0],"seed":42})).unwrap();
    assert_eq!(a, b);
}
#[test]
fn error_echoes_bounded_and_masked_wave105() {
    echo_bundle("clamp", json!({"x":[0.0],"lower":0.0,"upper":1.0}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave105() {
    manifest_file_current("capybara.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["x"]["items"]["type"],
        json!("number")
    );
    assert_eq!(c[0].input_schema["properties"]["x"]["minItems"], json!(1));
    assert_eq!(c[1].input_schema["properties"]["t"]["minimum"], json!(0));
    assert_eq!(
        c[1].input_schema["properties"]["t_max"]["minimum"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["delta_max"]["default"],
        json!(1.0)
    );
    assert_eq!(
        c[2].input_schema["properties"]["delta"]["minimum"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave105() {
    binary_bundle(
        br#"{"op":"clamp","input":{"x":[2.0],"lower":0.0,"upper":1.0}}"#,
        "clamp",
    );
}
#[test]
fn seed_beyond_i64_accepted_wave105() {
    // Python int seeds are arbitrary precision and PyRandom takes i128,
    // but the handler rejected seeds outside i64.
    let seed = 9223372036854775808u64;
    let a = handle_op("social", &json!({"x":[0.0],"g_best":[1.0],"seed":seed})).unwrap();
    let b = handle_op("social", &json!({"x":[0.0],"g_best":[1.0],"seed":seed})).unwrap();
    assert_eq!(a, b);
    assert!(handle_op("social", &json!({"x":[0.0],"g_best":[1.0],"seed":1.5})).is_err());
}
#[test]
fn social_shape_precheck_before_conversion_wave105() {
    // Dimension mismatch was checked only after converting every
    // element of both vectors.
    let g: Vec<serde_json::Value> = (0..100_000).map(|_| json!("x")).collect();
    let e = handle_op("social", &json!({"x":[0.0],"g_best":g,"r1":0.5})).unwrap_err();
    assert!(e.message.contains("dimension"), "{}", e.message);
}
