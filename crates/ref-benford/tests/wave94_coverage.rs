//! Wave94 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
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
fn valid_analyze_and_expected_preserved() {
    let o = analyze(&[10.0, 20.0, 30.0]).unwrap();
    assert_eq!(o["sample_size"], 3);
    assert_eq!(o["verdict"], "nonconformity");
    let e = handle_op("expected", &json!({})).unwrap();
    assert_eq!(e["distribution"].as_array().unwrap().len(), 9);
}

#[test]
fn mad_marginal_band_matches_nigrini() {
    // Nigrini first-digit MAD bands: close <=0.006, acceptable <=0.012,
    // marginal <=0.015, above nonconformity. The marginal ceiling was
    // 0.014, so MAD in (0.014, 0.015] was labelled nonconformity.
    let counts = [2370usize, 1761, 1249, 969, 792, 669, 580, 512, 1098];
    let mut numbers = Vec::new();
    for (i, c) in counts.iter().enumerate() {
        numbers.extend(std::iter::repeat_n((i + 1) as f64 * 10.0, *c));
    }
    let o = analyze(&numbers).unwrap();
    let mad = o["mad"].as_f64().unwrap();
    assert!(mad > 0.014 && mad <= 0.015, "fixture mad {mad}");
    assert_eq!(o["verdict"], "marginal_conformity", "mad {mad}");
}

#[test]
fn error_echoes_bounded_and_masked() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(e.message.len() <= 200, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{202e}'));
    let e = handle_op("analyze", &json!({"numbers":[1], big.clone():1})).unwrap_err();
    assert!(
        e.message.len() <= 200,
        "field echo {} chars",
        e.message.len()
    );
    assert!(!e.message.contains('\u{202e}'));
}

#[test]
fn manifest_file_regenerated_and_expected_schema_shaped() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/benford.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "checked-in manifest stale"
    );
    // additionalProperties:false with no properties object at all.
    assert_eq!(
        manifest().contracts[1].input_schema["properties"],
        json!({})
    );
}

#[test]
fn stdin_bounded() {
    let mut input = vec![b' '; 17 * 1024 * 1024];
    input.extend_from_slice(br#"{"op":"expected","input":{}}"#);
    let (ok, _out, err) = run_bin(&input);
    assert!(!ok, "unbounded stdin accepted");
    assert!(err.contains("stdin"), "{err}");
}

#[test]
fn envelope_strict() {
    let (ok, _o, _e) = run_bin(br#"{"op":"expected","input":{},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, _o, err) = run_bin(br#"{"op":"expected"}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, out, _e) = run_bin(br#"{"op":"expected","input":{}}"#);
    assert!(ok && out.contains("distribution"), "{out}");
}
