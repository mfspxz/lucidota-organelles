//! Wave156 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_cusum::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-cusum"))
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
fn msg(v: &serde_json::Value) -> String {
    handle_op("cusum", v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn fixture() -> Vec<f64> {
    let mut y = vec![0.0; 60];
    y.extend(vec![5.0; 60]);
    y.extend(vec![0.0; 60]);
    for (i, v) in y.iter_mut().enumerate() {
        *v += ((i * 13) % 5) as f64 * 0.05;
    }
    y
}

#[test]
fn valid_semantics_preserved_wave156() {
    let out = handle_op("cusum", &json!({"series": fixture()})).unwrap();
    assert_eq!(out["n"], json!(180));
    assert!(!out["alarms"].as_array().unwrap().is_empty());
    assert_eq!(
        handle_op("cusum", &json!({"series": []})).unwrap()["alarms"],
        json!([])
    );
    assert!(handle_op(
        "cusum",
        &json!({"series": fixture(), "k_sigma": 0, "h_sigma": 5,
        "min_gap": 0, "rebaseline_window": 0})
    )
    .is_ok());
}

#[test]
fn extended_invisibles_echo_and_rejection() {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&bad, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = json!({"series": [0.0, 1.0]});
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(&v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}

#[test]
fn missing_null_mistyped_distinct() {
    has(&msg(&json!({})), "series", "missing");
    has(&msg(&json!({"series": null})), "series", "null");
    has(&msg(&json!({"series": "x"})), "series", "string");
    has(
        &msg(&json!({"series": [], "k_sigma": null})),
        "k_sigma",
        "null",
    );
    has(
        &msg(&json!({"series": [], "k_sigma": "0.5"})),
        "k_sigma",
        "string",
    );
    has(
        &msg(&json!({"series": [], "h_sigma": true})),
        "h_sigma",
        "boolean",
    );
    has(
        &msg(&json!({"series": [], "min_gap": null})),
        "min_gap",
        "null",
    );
    has(
        &msg(&json!({"series": [], "min_gap": 1.5})),
        "min_gap",
        "number",
    );
    has(
        &msg(&json!({"series": [], "rebaseline_window": "10"})),
        "rebaseline_window",
        "string",
    );
}

#[test]
fn non_object_and_core_series_element_shape() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("cusum", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
    // Core defect: a mistyped series element was masked behind a generic
    // "series must be finite numbers" — index and actual shape unnamed.
    has(
        &msg(&json!({"series": [0.0, 1.0, "2"]})),
        "series[2]",
        "string",
    );
    has(&msg(&json!({"series": [0.0, null]})), "series[1]", "null");
    has(&msg(&json!({"series": [true]})), "series[0]", "boolean");
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "series[", "element"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    // Checked-in manifest JSON synced with code.
    let from_file: serde_json::Value =
        serde_json::from_str(include_str!("../manifests/cusum.v1.json")).unwrap();
    assert_eq!(
        from_file["contracts"][0]["mutation_class"],
        json!("read_only"),
        "{from_file}"
    );
    assert!(
        from_file["description"]
            .as_str()
            .unwrap()
            .contains("invisible"),
        "{from_file}"
    );
}

#[test]
fn cli_duplicate_keys_rejected() {
    let p = ["{\"op\":\"cusum\",\"\\u006fp\":\"cusum\",\"input\":{}}"].concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(br#"{"op":"cusum","input":{"series":[0,1],"s\u0065ries":[0]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
