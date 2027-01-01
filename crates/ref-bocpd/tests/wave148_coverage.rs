//! Wave148 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_bocpd::{handle_op, manifest, robust_sigma};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bocpd"))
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
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave148() {
    let mut y = vec![0.0; 20];
    y.extend(vec![10.0; 20]);
    let v = handle_op("bocpd", &json!({"series": y})).unwrap();
    assert_eq!(v["n"], json!(40));
    let probs = v["cp_probs"].as_array().unwrap();
    assert_eq!(probs.len(), 40);
    assert!(probs
        .iter()
        .all(|p| (0.0..=1.0).contains(&p.as_f64().unwrap())));
    assert!(
        probs
            .iter()
            .filter_map(|p| p.as_f64())
            .fold(0.0f64, f64::max)
            > 0.5,
        "{v}"
    );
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
    let m = msg("bocpd", &json!({"series":[0.0,1.0],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg(
        "bocpd",
        &json!({"series":[0.0,1.0],"bogus\u{3164}\u{2800}":1}),
    );
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("bocpd", &json!({})), "series", "missing");
    has(&msg("bocpd", &json!({"series":null})), "series", "null");
    has(&msg("bocpd", &json!({"series":"x"})), "series", "string");
    has(
        &msg("bocpd", &json!({"series":[0.0,null]})),
        "series[1]",
        "null",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,"x"]})),
        "series[1]",
        "string",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"lambda":null})),
        "lambda",
        "null",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"lambda":"x"})),
        "lambda",
        "string",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"cp_threshold":null})),
        "cp_threshold",
        "null",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"cp_threshold":"x"})),
        "cp_threshold",
        "string",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"min_gap":null})),
        "min_gap",
        "null",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"min_gap":"x"})),
        "min_gap",
        "string",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"min_gap":1.5})),
        "min_gap",
        "number",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"max_run":null})),
        "max_run",
        "null",
    );
    has(
        &msg("bocpd", &json!({"series":[0.0,1.0],"max_run":"x"})),
        "max_run",
        "string",
    );
}
#[test]
fn non_object_and_core_offset_tiny_step() {
    // Translation invariance: a 1e-13 step at offset 1.0 fell through
    // every absolute 1e-12 sigma floor to sigma=1.0 (the same step at
    // offset 0 was rescaled by max_abs and detected), so no candidate.
    let mut y = vec![1.0; 20];
    y.extend(vec![1.0 + 1e-13; 20]);
    let s = robust_sigma(&y);
    assert!(s > 0.0 && s < 1e-11, "sigma {s:e}");
    let v = handle_op("bocpd", &json!({"series": y})).unwrap();
    let max = v["cp_probs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p.as_f64())
        .fold(0.0f64, f64::max);
    assert!(max > 0.5, "offset tiny step cp max {max}: {v}");
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("bocpd", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}
#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in [
        "lambda > 1 exclusive",
        "cp_threshold in [0, 1]",
        "min_gap default 7",
        "max_run default 500",
        "integers within 2^53",
        "10000000 work cap",
        "series length in [2, 1000000]",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"bocpd\",\"\\u006fp\":\"bocpd\",\"input\":{\"series\":[0.0,1.0]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"bocpd","input":{"series":[0.0,1.0],"series":[0.0,2.0]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
