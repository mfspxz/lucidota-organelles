//! Wave107 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_liquid_time::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-liquid-time"))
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
    let o = handle_op("sigmoid", &json!({"x":[0,1]})).unwrap();
    assert!((o["y"][1].as_f64().unwrap() - 0.7310585786300049).abs() < 1e-12);
    let o = handle_op(
        "step",
        &json!({"x":[1],"I":[0],"W":[[0,0]],"b":[0],"tau":2,"A":[4],"dt":0.1}),
    )
    .unwrap();
    assert!((o["x_new"][0].as_f64().unwrap() - 1.1).abs() < 1e-12);
    assert_eq!(o["tau_sys"], json!(1.0));
}
#[test]
fn error_echoes_bounded_and_masked_wave107() {
    echo_bundle("sigmoid", json!({"x":[0]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave107() {
    manifest_file_current("liquid-time.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["x"]["items"]["type"],
        json!("number")
    );
    assert_eq!(c[0].input_schema["properties"]["x"]["minItems"], json!(1));
    assert_eq!(
        c[1].input_schema["properties"]["W"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(c[2].input_schema["properties"]["tau"]["minimum"], json!(0));
    assert_eq!(c[2].input_schema["properties"]["dt"]["default"], json!(0.1));
    assert_eq!(
        c[3].input_schema["properties"]["I_seq"]["minItems"],
        json!(1)
    );
    assert_eq!(c[3].input_schema["properties"]["dt"]["default"], json!(0.1));
}
#[test]
fn binary_surface_bounded_wave107() {
    binary_bundle(br#"{"op":"sigmoid","input":{"x":[0]}}"#, "sigmoid");
}
#[test]
fn tau_sys_mean_overflow_wave107() {
    // Each tau/(1+tau*f) term was 1e308 (f=0); summing before dividing
    // by hidden overflowed to inf and the finite mean was rejected.
    let o = handle_op(
        "step",
        &json!({"x":[0,0],"I":[0],
        "W":[[0,0,0],[0,0,0]],"b":[-1000,-1000],"tau":1e308,"A":[0,0],"dt":0.1}),
    )
    .unwrap();
    assert_eq!(o["tau_sys"], json!(1e308));
    assert_eq!(o["x_new"], json!([0.0, 0.0]));
}
#[test]
fn tiny_tau_zero_state_wave107() {
    // dt/tau overflowed to inf and xi=0 gave 0 * -inf = NaN, rejecting
    // the finite Euler result dt*f*A = 20.
    let o = handle_op(
        "step",
        &json!({"x":[0],"I":[0],"W":[[0,0]],"b":[0],
        "tau":1e-308,"A":[4],"dt":10}),
    )
    .unwrap();
    assert!(
        (o["x_new"][0].as_f64().unwrap() - 20.0).abs() < 1e-12,
        "{o}"
    );
    assert!(o["tau_sys"].as_f64().unwrap() > 0.0, "{o}");
}
