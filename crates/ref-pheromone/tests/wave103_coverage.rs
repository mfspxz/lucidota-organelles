//! Wave103 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_pheromone::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pheromone"))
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
fn valid_semantics_preserved_wave103() {
    assert_eq!(
        handle_op("clamp_limit", &json!({"limit":5000})).unwrap()["limit"],
        json!(1000)
    );
    assert_eq!(
        handle_op("clamp_limit", &json!({"limit":0})).unwrap()["limit"],
        json!(1)
    );
    let o = handle_op(
        "decay",
        &json!({"rows":[{"age_hours":1,"half_life_seconds":3600,"signal_value":8}]}),
    )
    .unwrap();
    assert_eq!(o["rows"][0]["decayed_value"], json!(4.0));
    assert_eq!(o["rows_seen"], json!(1));
    let o = handle_op("signal_report", &json!({"surface_key":"k"})).unwrap();
    assert_eq!(o["status"], json!("PASS"));
    assert_eq!(o["signal_kind"], json!("used"));
    assert_eq!(o["signal_value"], json!(1.0));
    assert_eq!(o["pheromone_uuid"], json!(null));
}

#[test]
fn error_echoes_bounded_and_masked_wave103() {
    echo_bundle("clamp_limit", json!({"limit":1}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave103() {
    manifest_file_current("pheromone.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["limit"]["maximum"],
        json!(9223372036854775807i64)
    );
    let items = &c[1].input_schema["properties"]["rows"]["items"];
    assert_eq!(items["properties"]["age_hours"]["minimum"], json!(0));
    assert_eq!(
        c[2].input_schema["properties"]["surface_key"]["minLength"],
        json!(1)
    );
}

#[test]
fn binary_surface_bounded_wave103() {
    binary_bundle(
        br#"{"op":"clamp_limit","input":{"limit":5}}"#,
        "clamp_limit",
    );
}

#[test]
fn canonical_identity_wave103() {
    // identity() was non-blank/unpadded/<=4096 chars only: bidi /
    // invisible lookalikes were distinct surfaces beside the plain.
    for v in [
        json!({"surface_key":"k\u{202e}"}),
        json!({"surface_key":"k","signal_kind":"used\u{200b}"}),
        json!({"surface_key":"k","pheromone_uuid":"u\u{feff}"}),
    ] {
        assert!(
            handle_op("signal_report", &v).is_err(),
            "lookalike accepted: {v}"
        );
    }
}

#[test]
fn decay_log_domain_wave103() {
    // 0.5^(hours/(half/3600)) underflowed to 0 at exponent 1080
    // while signal*that is representable: 1e308 * 2^-1080 = 2^-57ish.
    let o = handle_op(
        "decay",
        &json!({"rows":[{"age_hours":3e307,
        "half_life_seconds":1e308,"signal_value":1e308}]}),
    )
    .unwrap();
    let d = o["rows"][0]["decayed_value"].as_f64().unwrap();
    let want = (1e308f64.ln() - 1080.0 * std::f64::consts::LN_2).exp();
    assert!(
        d > 0.0 && (d / want - 1.0).abs() < 1e-9,
        "decayed {d} want {want}"
    );
    // Genuine underflow stays 0.
    let o = handle_op(
        "decay",
        &json!({"rows":[{"age_hours":1e6,
        "half_life_seconds":3600,"signal_value":1}]}),
    )
    .unwrap();
    assert_eq!(o["rows"][0]["decayed_value"], json!(0.0));
}
