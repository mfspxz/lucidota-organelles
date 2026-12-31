//! Wave105 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_nlms::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-nlms"))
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
    assert_eq!(
        handle_op("predict", &json!({"weights":[1,2],"x":[3,4]})).unwrap()["prediction"],
        json!(11.0)
    );
    let o = handle_op("update", &json!({"weights":[0,0],"x":[1,0],"target":1})).unwrap();
    assert_eq!(o["error"], json!(1.0));
    let o = handle_op("train", &json!({"weights":[0],"samples":[[[1],1],[[1],1]]})).unwrap();
    assert_eq!(o["n_samples"], json!(2));
}
#[test]
fn error_echoes_bounded_and_masked_wave105() {
    echo_bundle("predict", json!({"weights":[1],"x":[1]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave105() {
    manifest_file_current("nlms.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["weights"]["items"]["type"],
        json!("number")
    );
    assert_eq!(
        c[0].input_schema["properties"]["weights"]["minItems"],
        json!(1)
    );
    assert_eq!(c[1].input_schema["properties"]["mu"]["default"], json!(0.5));
    assert_eq!(c[1].input_schema["properties"]["mu"]["maximum"], json!(2));
    assert_eq!(
        c[2].input_schema["properties"]["samples"]["items"]["maxItems"],
        json!(2)
    );
}
#[test]
fn binary_surface_bounded_wave105() {
    binary_bundle(
        br#"{"op":"predict","input":{"weights":[1],"x":[2]}}"#,
        "predict",
    );
}
#[test]
fn public_predict_cancelling_overflow_wave105() {
    // Pub predict was the naive dot: products overflowed to inf-inf=NaN
    // while the true sum is 0 (checked_predict already scaled).
    assert_eq!(ref_nlms::predict(&[1e308, -1e308], &[10.0, 10.0]), 0.0);
    assert_eq!(ref_nlms::predict(&[1.0, 2.0], &[3.0, 4.0]), 11.0);
}
#[test]
fn train_total_work_budget_wave105() {
    // Samples (100k) and dimension (1M) were capped separately, total
    // update work was not: 200 samples x 100k dim ran unbounded total.
    let samples: Vec<serde_json::Value> =
        (0..200).map(|_| json!([vec![0.0; 100_000], 1])).collect();
    let e = handle_op(
        "train",
        &json!({"weights":vec![0.0;100_000],"samples":samples}),
    )
    .unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
