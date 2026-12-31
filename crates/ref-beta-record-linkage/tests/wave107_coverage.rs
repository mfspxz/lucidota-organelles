//! Wave107 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_beta_record_linkage::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-beta-record-linkage"))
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
fn valid_semantics_preserved_wave107() {
    let o = handle_op(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":3,"nonmatches":1}),
    )
    .unwrap();
    assert!((o["posterior_mean"].as_f64().unwrap() - 4.0 / 6.0).abs() < 1e-12);
    let o = handle_op(
        "evidence",
        &json!({"alpha":1,"beta":9,"fields":[
        {"name":"surname","m":0.9,"u":0.01,"agree":true},
        {"name":"city","m":0.8,"u":0.2,"agree":false}]}),
    )
    .unwrap();
    assert!((o["likelihood_ratio"].as_f64().unwrap() - 22.5).abs() < 1e-9);
    assert!((o["posterior_match_prob"].as_f64().unwrap() - 2.5 / 3.5).abs() < 1e-12);
}
#[test]
fn manifest_file_and_schema_bounds_current_wave107() {
    manifest_file_current("beta-record-linkage.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["level"]["default"],
        json!(0.95)
    );
    let items = &c[1].input_schema["properties"]["fields"]["items"];
    assert_eq!(items["additionalProperties"], json!(false));
    assert_eq!(items["properties"]["name"]["minLength"], json!(1));
    assert_eq!(items["properties"]["name"]["maxLength"], json!(4096));
    assert_eq!(items["properties"]["m"]["maximum"], json!(1));
    assert_eq!(items["properties"]["agree"]["type"], json!("boolean"));
    assert_eq!(items["required"], json!(["name", "m", "u", "agree"]));
}
#[test]
fn binary_surface_bounded_wave107() {
    binary_bundle(
        br#"{"op":"posterior","input":{"alpha":1,"beta":1,"matches":3,"nonmatches":1}}"#,
        "posterior",
    );
}
#[test]
fn canonical_field_name_wave107() {
    for bad in ["x\u{200b}", "x\u{202e}y", "x\u{0007}y"] {
        let v = json!({"alpha":1,"beta":1,"fields":[{"name":bad,"m":0.9,"u":0.1,"agree":true}]});
        assert!(
            handle_op("evidence", &v).is_err(),
            "lookalike name accepted: {bad:?}"
        );
    }
}
#[test]
fn total_field_name_text_budget_wave107() {
    // Field count and per-name chars were capped, total name text was
    // not: 3000 x ~3900-byte names were cloned into seen/rows.
    let fields: Vec<_> = (0..3000)
        .map(|i| {
            json!({
        "name": format!("{}{i}", "a".repeat(3890)), "m":0.9,"u":0.1,"agree":true})
        })
        .collect();
    let e = handle_op("evidence", &json!({"alpha":1,"beta":1,"fields":fields})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
#[test]
fn large_parameter_credible_interval_wave107() {
    // Beta(1e12,1e12): sd 3.5355e-7, 95% CI is 0.5 +- 6.93e-7 and the
    // median is 0.5. Continued-fraction CDF cancellation put the lower
    // bound and median on the wrong side of the mean.
    let o = handle_op(
        "posterior",
        &json!({"alpha":1e12,"beta":1e12,"matches":0,"nonmatches":0}),
    )
    .unwrap();
    let ci = o["credible_interval"].as_array().unwrap();
    let (lo, hi) = (ci[0].as_f64().unwrap(), ci[1].as_f64().unwrap());
    assert!((lo - (0.5 - 6.9295e-7)).abs() < 1e-9, "lo {lo}");
    assert!((hi - (0.5 + 6.9295e-7)).abs() < 1e-9, "hi {hi}");
    assert!((o["median"].as_f64().unwrap() - 0.5).abs() < 1e-12, "{o}");
}
