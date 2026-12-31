use ref_ltc::{handle_op, manifest};
use serde_json::json;
fn weights() -> serde_json::Value {
    json!({"Wx_f":[[0.0]],"WI_f":[[0.0]],"b_f":[0.0],
           "Wx_tau":[[0.0]],"WI_tau":[[0.0]],"b_tau":[0.0]})
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ltc"))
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
fn schema(c: usize, prop: &str) -> serde_json::Value {
    manifest().contracts[c].input_schema["properties"][prop].clone()
}

#[test]
fn valid_semantics_preserved_wave116() {
    let v = handle_op(
        "step",
        &json!({"x":[0.0],"I":[0.0],"dt":0.1,"weights":weights()}),
    )
    .unwrap();
    assert!((v["x"][0].as_f64().unwrap() - 0.09803921568627451).abs() < 1e-12);
    let v = handle_op("feature_hash", &json!({"text":"hello","dim":4})).unwrap();
    assert_eq!(v["vector"].as_array().unwrap().len(), 4);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave116() {
    manifest_file_current("ltc.v1.json");
    assert_eq!(schema(0, "x")["items"]["type"], json!("number"));
    assert_eq!(schema(0, "x")["maxItems"], json!(512));
    assert_eq!(schema(0, "I")["maxItems"], json!(1024));
    assert_eq!(schema(0, "weights")["additionalProperties"], json!(false));
    assert_eq!(
        schema(0, "weights")["required"],
        json!(["Wx_f", "WI_f", "b_f", "Wx_tau", "WI_tau", "b_tau"])
    );
    assert_eq!(schema(2, "text")["maxLength"], json!(1000000));
    assert_eq!(schema(2, "dim")["minimum"], json!(0));
    assert_eq!(schema(2, "dim")["maximum"], json!(1024));
    assert_eq!(schema(2, "dim")["default"], json!(32));
    assert_eq!(schema(2, "seed")["maxLength"], json!(4096));
    assert_eq!(schema(1, "dt_scale")["default"], json!(1.0 / 3600.0));
}
#[test]
fn binary_surface_bounded_wave116() {
    binary_bundle(br#"{"op":"constants","input":{}}"#, "constants");
}
#[test]
fn seed_canonical_identity_wave116() {
    // Bidi/invisible lookalikes and padding passed the controls-only seed check.
    for seed in ["a\u{202e}b", "a\u{200b}b", " seed", "seed ", ""] {
        assert!(
            handle_op("feature_hash", &json!({"text":"x","seed":seed})).is_err(),
            "{seed:?}"
        );
    }
    assert!(handle_op("feature_hash", &json!({"text":"x","seed":"ltc-fh"})).is_ok());
}
#[test]
fn sequence_exact_t_and_negative_zero_wave116() {
    // Integer t >2^53 was silently rounded by as_f64.
    assert!(handle_op(
        "sequence",
        &json!({"sequence":[[9007199254740993u64,[0.0]]],
        "weights":weights()})
    )
    .is_err());
    assert!(handle_op(
        "sequence",
        &json!({"sequence":[[9007199254740992u64,[0.0]]],
        "weights":weights()})
    )
    .is_ok());
    // Sequence states echoed -0.0 (step normalizes, sequence did not).
    let v = handle_op(
        "sequence",
        &json!({"sequence":[[0.0,[0.0]]],"x0":[-0.0],
        "weights":weights()}),
    )
    .unwrap();
    assert!(v["x"][0].as_f64().unwrap().is_sign_positive(), "{v}");
    assert!(
        v["states"][0][0].as_f64().unwrap().is_sign_positive(),
        "{v}"
    );
}
#[test]
fn preactivation_cancellation_not_nan_wave116() {
    // Wx_tau*x and WI_tau*I each overflow to +/-inf; their true sum is 0,
    // so tau = sigmoid(0)+epsilon and the step is the zero-weight step.
    let mut w = weights();
    w["Wx_tau"] = json!([[1.7e308]]);
    w["WI_tau"] = json!([[-1.7e308]]);
    let v = handle_op("step", &json!({"x":[2.0],"I":[2.0],"dt":0.1,"weights":w})).unwrap();
    // f=0.5, attractor 1: dx = 0.1*((-2 + 0.5*(1-2))/0.51)
    let want = 2.0 + 0.1 * (-2.5 / 0.51);
    assert!(
        (v["x"][0].as_f64().unwrap() - want).abs() < 1e-12,
        "{v} want {want}"
    );
}
