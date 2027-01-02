// Wave165: ref-benford 30 -> 36. Composition: 1 guard + 5 defect.
use ref_benford::{analyze, handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-benford"))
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

#[test]
fn guard_valid_semantics_preserved() {
    let o = analyze(&[10.0, 20.0, 30.0]).unwrap();
    assert_eq!(o["sample_size"], 3);
    let o = handle_op("expected", &json!({})).unwrap();
    assert_eq!(o["distribution"].as_array().unwrap().len(), 9);
    let (ok, stdout, _) = run_bin(br#"{"op":"analyze","input":{"numbers":[10,20]}}"#);
    assert!(ok, "{stdout}");
}

#[test]
fn field_shapes_named_and_space_echoes_masked() {
    // Non-object input and unknown fields did not name the actual
    // JSON shape; unicode space separators leaked through echoes.
    let e = handle_op("analyze", &json!([])).unwrap_err();
    assert!(e.message.contains("array"), "{}", e.message);
    let e = handle_op("analyze", &json!({"bogus": [1]})).unwrap_err();
    assert!(
        e.message.contains("bogus") && e.message.contains("array"),
        "{}",
        e.message
    );
    let e = handle_op("analyze\u{a0}\u{2003}", &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{a0}') && !e.message.contains('\u{2003}'),
        "echo leaked space lookalikes: {}",
        e.message
    );
}

#[test]
fn cli_envelope_shapes_distinct() {
    // Every envelope defect collapsed into one generic message, so
    // non-object / unknown-field / mistyped-op / missing-input were
    // indistinguishable (and unknown-field echoes were unmasked).
    let (ok, _, stderr) = run_bin(b"[1,2]");
    assert!(!ok && stderr.contains("array"), "{stderr}");
    let (ok, _, stderr) = run_bin("{\"op\":\"expected\",\"input\":{},\"x\u{e0100}\":1}".as_bytes());
    assert!(
        !ok && stderr.contains("unknown") && !stderr.contains('\u{e0100}'),
        "{stderr}"
    );
    let (ok, _, stderr) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && stderr.contains("number"), "{stderr}");
    let (ok, _, stderr) = run_bin(br#"{"op":null,"input":{}}"#);
    assert!(!ok && stderr.contains("null"), "{stderr}");
    let (ok, _, stderr) = run_bin(br#"{"op":"expected"}"#);
    assert!(!ok && stderr.contains("missing"), "{stderr}");
}

#[test]
fn cli_number_literals_exact_or_rejected() {
    // Integer literals beyond u64 (and float mantissas beyond exact
    // f64 precision) rounded through f64 before the first digit was
    // read: 9999999999999999999999 (22 nines) analyzed as digit 1.
    let (ok, stdout, stderr) =
        run_bin(br#"{"op":"analyze","input":{"numbers":[9999999999999999999999]}}"#);
    assert!(
        !ok && stderr.contains("exact"),
        "rounded literal analyzed: ok={ok} stdout={stdout} stderr={stderr}"
    );
    let (ok, _, stderr) =
        run_bin(br#"{"op":"analyze","input":{"numbers":[9.999999999999999999e22]}}"#);
    assert!(!ok && stderr.contains("exact"), "{stderr}");
    // Exactly-representable large values still analyze.
    let (ok, stdout, stderr) =
        run_bin(br#"{"op":"analyze","input":{"numbers":[18446744073709551615,1e30]}}"#);
    assert!(ok, "{stderr}");
    assert!(stdout.contains("\"sample_size\":2"), "{stdout}");
}

#[test]
fn analyze_element_errors_name_index() {
    // Direct analyze() reported a bare "finite non-zero required"
    // with no index, unlike the organelle surface (wave129).
    let e = analyze(&[10.0, 0.0]).unwrap_err();
    assert!(e.message.contains("[1]"), "{}", e.message);
    let e = analyze(&[10.0, 20.0, f64::NAN]).unwrap_err();
    assert!(e.message.contains("[2]"), "{}", e.message);
    let e = analyze(&[f64::INFINITY]).unwrap_err();
    assert!(e.message.contains("[0]"), "{}", e.message);
}

#[test]
fn manifest_declares_strict_and_checked_in_sync() {
    let m = manifest();
    assert!(m.description.contains("strict"), "{}", m.description);
    for c in &m.contracts {
        assert!(
            c.description.contains("strict"),
            "{}: {}",
            c.op,
            c.description
        );
    }
    // The checked-in manifest must stay byte-equivalent (as JSON)
    // to manifest(); drift means consumers validate against a
    // different contract than the handler enforces.
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/benford.v1.json");
    let checked: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(checked, serde_json::to_value(&m).unwrap());
}
