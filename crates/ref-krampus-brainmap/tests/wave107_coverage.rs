//! Wave107 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_krampus_brainmap::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-krampus-brainmap"))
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
    let o = handle_op(
        "full_features",
        &json!({"operator":{"a":1,"b":1},"psyche":{"b":2}}),
    )
    .unwrap();
    assert_eq!(o["features"], json!({"a":1,"b":2}));
    let o = handle_op(
        "master_vector",
        &json!({"features":{"operator_visceral_ratio":0.5}}),
    )
    .unwrap();
    assert_eq!(o["master"]["visceral_ratio"], json!(0.5));
    assert_eq!(o["master"].as_object().unwrap().len(), 24);
    let o = handle_op("brain_xyz", &json!({"master":{"directive_ratio":16}})).unwrap();
    assert_eq!(o, json!({"x":1.0,"y":0.0,"z":0.0}));
}
#[test]
fn error_echoes_bounded_and_masked_wave107() {
    echo_bundle("brain_xyz", json!({"master":{}}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave107() {
    manifest_file_current("krampus-brainmap.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["operator"]["additionalProperties"]["type"],
        json!("number")
    );
    assert_eq!(
        c[0].input_schema["properties"]["operator"]["additionalProperties"]["minimum"],
        json!(0)
    );
    assert_eq!(
        c[1].input_schema["properties"]["features"]["additionalProperties"]["type"],
        json!("number")
    );
    assert_eq!(
        c[2].input_schema["properties"]["master"]["additionalProperties"]["minimum"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave107() {
    binary_bundle(br#"{"op":"brain_xyz","input":{"master":{}}}"#, "brain_xyz");
}
#[test]
fn canonical_feature_key_wave107() {
    for bad in ["a\u{200b}", "a\u{202e}b", "a\u{0007}b"] {
        let mut m = serde_json::Map::new();
        m.insert(bad.to_string(), json!(1));
        let v = json!({"operator": serde_json::Value::Object(m)});
        assert!(
            handle_op("full_features", &v).is_err(),
            "lookalike key accepted: {bad:?}"
        );
    }
}
#[test]
fn total_feature_key_text_budget_wave107() {
    // Key count and per-key chars were capped, total key text was not:
    // 3000 x ~3900-byte keys were cloned into the merged map.
    let mut m = serde_json::Map::new();
    for i in 0..3000 {
        m.insert(format!("{}{i}", "a".repeat(3890)), json!(1));
    }
    let v = json!({"operator": serde_json::Value::Object(m)});
    let e = handle_op("full_features", &v).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
