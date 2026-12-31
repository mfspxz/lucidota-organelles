use ref_caputo::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-caputo"))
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

#[test]
fn valid_semantics_preserved_wave108() {
    let o = handle_op("gamma", &json!({"z": 5})).unwrap();
    assert!((o["gamma"].as_f64().unwrap() - 24.0).abs() < 1e-9);
    let o = handle_op("decay", &json!({"t": [1], "alpha": 1})).unwrap();
    assert!((o["decay"][0].as_f64().unwrap() - 1.0).abs() < 1e-12);
    let o = handle_op(
        "ssm_step",
        &json!({"h_history": [], "x": [2], "alpha": 0.5,
        "A": [[0]], "B": [[3]], "C": [[1]]}),
    )
    .unwrap();
    assert_eq!(o["h_new"], json!([6.0]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave108() {
    manifest_file_current("caputo.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[1].input_schema["properties"]["f"]["items"]["type"],
        json!("number")
    );
    assert_eq!(c[1].input_schema["properties"]["f"]["minItems"], json!(1));
    assert_eq!(
        c[2].input_schema["properties"]["t"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[2].input_schema["properties"]["scale"]["default"],
        json!(1.0)
    );
    assert_eq!(
        c[3].input_schema["properties"]["A"]["items"]["items"]["type"],
        json!("number")
    );
    assert_eq!(c[3].input_schema["properties"]["dt"]["default"], json!(0.1));
}
#[test]
fn binary_surface_bounded_wave108() {
    binary_bundle(br#"{"op":"gamma","input":{"z":5}}"#, "gamma");
}
#[test]
fn derivative_split_overflow_wave108() {
    // f' was f[j+1]/dt - f[j]/dt: constant 1e308 over dt=0.001 gave
    // inf-inf=NaN for a zero derivative.
    let o = handle_op(
        "derivative",
        &json!({"f": [1e308, 1e308, 1e308],
        "t": [0, 0.001, 0.002], "alpha": 0.5}),
    )
    .unwrap();
    assert_eq!(o["derivative"], json!([0.0, 0.0, 0.0]));
    // (t[k]-t_mid)^-alpha overflowed to inf although times dt is ~0.49:
    // f'=1, gap=1e-308, alpha=0.999, dt=1e-308.
    let o = handle_op(
        "derivative",
        &json!({"f": [0, 1e-308, 1e-308],
        "t": [0, 1e-308, 1.5e-308], "alpha": 0.999}),
    )
    .unwrap();
    let d = o["derivative"][2].as_f64().unwrap();
    assert!(d > 0.0001 && d < 0.002, "derivative {d}"); // prefactor 1/Gamma(0.001)~0.001
}
#[test]
fn large_alpha_decay_and_ssm_wave108() {
    // Gamma(180) overflows f64, but 180^179/Gamma(180) ~ 4.43e76 is finite;
    // the finite-gamma admission rejected it. Same for ssm_step alpha=200.
    let o = handle_op("decay", &json!({"t": [180], "alpha": 180})).unwrap();
    let v = o["decay"][0].as_f64().unwrap();
    assert!((v / 4.426693917026562e76 - 1.0).abs() < 1e-9, "decay {v}");
    let o = handle_op(
        "ssm_step",
        &json!({"h_history": [[1]], "x": [0], "alpha": 200,
        "A": [[1]], "B": [[1]], "C": [[1]]}),
    )
    .unwrap();
    assert_eq!(o["h_new"], json!([1.0]));
}
#[test]
fn ssm_weight_offset_and_matvec_cancellation_wave108() {
    // offset=(len-k)*dt overflowed to inf for the older entry, zeroing its
    // weight: alpha=0.5, dt=1e308, weights should be ~0.4142/0.5858.
    let o = handle_op(
        "ssm_step",
        &json!({"h_history": [[1], [0]], "x": [0],
        "alpha": 0.5, "A": [[1]], "B": [[1]], "C": [[1]], "dt": 1e308}),
    )
    .unwrap();
    let h = o["h_new"][0].as_f64().unwrap();
    assert!((h - 0.4142135623730951).abs() < 1e-12, "h {h}");
    // B.x terms 2e308 and -2e308 overflowed individually; sum is 0.
    let o = handle_op(
        "ssm_step",
        &json!({"h_history": [], "x": [2, 2], "alpha": 0.5,
        "A": [[0]], "B": [[1e308, -1e308]], "C": [[1]]}),
    )
    .unwrap();
    assert_eq!(o["h_new"], json!([0.0]));
}
