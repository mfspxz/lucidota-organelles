//! Wave106 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_shap::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-shap"))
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
fn valid_semantics_preserved_wave106() {
    let o = handle_op("kernel_weight", &json!({"subset_size":1,"feature_count":3})).unwrap();
    assert!((o["weight"].as_f64().unwrap() - 1.0 / 6.0).abs() < 1e-12);
    let o = handle_op(
        "exact_shapley",
        &json!({"values":[0,2,4,10],
        "feature_index":0,"feature_count":2}),
    )
    .unwrap();
    assert!((o["shapley_value"].as_f64().unwrap() - 4.0).abs() < 1e-9);
    let o = handle_op(
        "mean_abs",
        &json!({"feature_names":["a","b"],
        "tensor":[[1,-2,99],[3,4,-99]]}),
    )
    .unwrap();
    assert_eq!(o["ranked"][0]["feature"], json!("b"));
    assert_eq!(o["ranked"][0]["mean_abs_shap"], json!(3.0));
}
#[test]
fn error_echoes_bounded_and_masked_wave106() {
    echo_bundle("kernel_weight", json!({"subset_size":0,"feature_count":1}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave106() {
    manifest_file_current("shap.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["subset_size"]["maximum"],
        json!(169)
    );
    assert_eq!(
        c[1].input_schema["properties"]["feature_index"]["maximum"],
        json!(29)
    );
    assert_eq!(
        c[1].input_schema["properties"]["values"]["minItems"],
        json!(2)
    );
    assert_eq!(
        c[2].input_schema["properties"]["feature_names"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["feature_names"]["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[2].input_schema["properties"]["feature_names"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["tensor"]["minItems"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave106() {
    binary_bundle(
        br#"{"op":"kernel_weight","input":{"subset_size":1,"feature_count":3}}"#,
        "kernel_weight",
    );
}
#[test]
fn canonical_feature_identity_wave106() {
    // Feature names rejected blank/padded but not control/invisible/bidi:
    // a lookalike was a distinct feature beside the plain form.
    for bad in ["a\u{200b}", "a\u{202e}b", "a\u{0007}b"] {
        let v = json!({"feature_names":[bad],"tensor":[[1,0]]});
        assert!(
            handle_op("mean_abs", &v).is_err(),
            "lookalike feature accepted: {bad:?}"
        );
    }
}
#[test]
fn total_feature_name_text_budget_wave106() {
    // Name count and per-name chars were capped, total text was not:
    // 3000 x ~3900-byte names were cloned before any total bound.
    // (A rescaled mean_abs accumulation was withdrawn: wave14 pins
    // huge-row overflow rejection as semantics.)
    let a = "a".repeat(3900);
    let names: Vec<serde_json::Value> = (0..3000).map(|_| json!(a)).collect();
    let e = handle_op("mean_abs", &json!({"feature_names":names,"tensor":[[1,0]]})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
