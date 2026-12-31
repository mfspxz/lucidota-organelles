//! Wave104 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_counterfactual::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-counterfactual"))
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
fn valid_semantics_preserved_wave104() {
    let o = handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y",
        "data":{"t":[1,1,0,0],"y":[10,12,4,6]},"confounders":["age"]}),
    )
    .unwrap();
    assert_eq!(o["ate_estimate"], json!(6.0));
    assert_eq!(o["confounders"], json!(["age"]));
    assert_eq!(o["refutation_passed"], json!(true));
    let h = handle_op(
        "heterogeneous",
        &json!({"treatment":"t","outcome":"y",
        "data":{"t":[1,0],"y":[3,1]}}),
    )
    .unwrap();
    assert_eq!(h["overall"], json!(2.0));
    let r = handle_op(
        "refutation",
        &json!({"ate_estimate":1.5,"refutation_passed":true}),
    )
    .unwrap();
    assert_eq!(r["placebo_treatment"], json!(true));
    let n = handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y",
        "data":{"t":[],"y":[]}}),
    )
    .unwrap();
    assert_eq!(n["ate_estimate"], json!(null));
}
#[test]
fn error_echoes_bounded_and_masked_wave104() {
    echo_bundle(
        "refutation",
        json!({"ate_estimate":1,"refutation_passed":true}),
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave104() {
    manifest_file_current("counterfactual.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["treatment"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["data"]["additionalProperties"]["type"],
        json!("array")
    );
    assert_eq!(
        c[0].input_schema["properties"]["confounders"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["methods"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["methods"]["items"]["minLength"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave104() {
    binary_bundle(
        br#"{"op":"refutation","input":{"ate_estimate":1,"refutation_passed":true}}"#,
        "refutation",
    );
}
#[test]
fn canonical_identity_wave104() {
    // Identity rejected blank/padded but not control/invisible/
    // bidi: a lookalike confounder evaded the treatment-collision
    // check and lookalike methods were distinct verdict keys.
    let v = json!({"treatment":"t","outcome":"y","data":{"t":[1,0],"y":[2,1]},
        "confounders":["t\u{202e}"]});
    assert!(
        handle_op("estimate", &v).is_err(),
        "lookalike confounder accepted"
    );
    let v = json!({"ate_estimate":1,"refutation_passed":true,
        "methods":["placebo","placebo\u{200b}"]});
    assert!(
        handle_op("refutation", &v).is_err(),
        "lookalike method accepted"
    );
}
#[test]
fn total_identity_text_budget_wave104() {
    // Count and per-name chars were capped, total text was not:
    // 3000 confounders x ~3900-byte names cloned into output
    // with no total bound (same for methods).
    let conf: Vec<serde_json::Value> = (0..3000)
        .map(|i| json!(format!("c{i}{}", "x".repeat(3900))))
        .collect();
    let v = json!({"treatment":"t","outcome":"y","data":{"t":[1,0],"y":[2,1]},"confounders":conf});
    let e = handle_op("estimate", &v).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
