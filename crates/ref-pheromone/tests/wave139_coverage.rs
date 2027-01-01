//! Wave139 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_pheromone::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pheromone"))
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

fn shape_named(op: &str) {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op(op, &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}

fn manifest_readonly() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
}

#[test]
fn valid_semantics_preserved_wave139() {
    let o = handle_op("clamp_limit", &json!({"limit":5})).unwrap();
    assert_eq!(o["limit"], json!(5));
    let o = handle_op(
        "decay",
        &json!({"rows":[{"age_hours":0,"half_life_seconds":3600,"signal_value":2}]}),
    )
    .unwrap();
    assert_eq!(o["rows"][0]["decayed_value"], json!(2.0));
    let o = handle_op("signal_report", &json!({"surface_key":"s1"})).unwrap();
    assert_eq!(o["status"], json!("PASS"));
}

#[test]
fn extended_invisibles_masked_marked_and_identity() {
    let op = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    let e = handle_op("signal_report", &json!({"surface_key":"s\u{e0100}"})).unwrap_err();
    assert!(e.message.contains("surface_key"), "{}", e.message);
    let e = handle_op(
        "signal_report",
        &json!({"surface_key":"s","signal_kind":"k\u{3164}"}),
    )
    .unwrap_err();
    assert!(e.message.contains("signal_kind"), "{}", e.message);
}

#[test]
fn missing_null_mistyped_distinct() {
    let e = handle_op("clamp_limit", &json!({})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("limit"),
        "{}",
        e.message
    );
    let e = handle_op("clamp_limit", &json!({"limit":null})).unwrap_err();
    assert!(
        e.message.contains("limit") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("clamp_limit", &json!({"limit":"x"})).unwrap_err();
    assert!(
        e.message.contains("limit") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op("decay", &json!({})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("rows"),
        "{}",
        e.message
    );
    let e = handle_op(
        "decay",
        &json!({"rows":[{"half_life_seconds":1,"signal_value":1}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("rows[0].age_hours") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op(
        "decay",
        &json!({"rows":[{"age_hours":null,"half_life_seconds":1,"signal_value":1}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("rows[0].age_hours") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("decay", &json!({"rows":["x"]})).unwrap_err();
    assert!(
        e.message.contains("rows[0]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op("signal_report", &json!({"surface_key":"s","execute":null})).unwrap_err();
    assert!(
        e.message.contains("execute") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op(
        "signal_report",
        &json!({"surface_key":"s","signal_value":"x"}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("signal_value") && e.message.contains("string"),
        "{}",
        e.message
    );
}

#[test]
fn non_object_shape_named() {
    shape_named("clamp_limit");
}

#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let m = serde_json::to_value(manifest()).unwrap();
    let decay = &m["contracts"][1]["input_schema"]["properties"]["rows"]["items"];
    assert_eq!(
        decay["required"],
        json!(["age_hours", "half_life_seconds", "signal_value"]),
        "{decay}"
    );
    let decay_s = m["contracts"][1]["input_schema"].to_string();
    assert!(
        decay_s.contains("> 0") && decay_s.contains("\"default\":20"),
        "{decay_s}"
    );
    let sig = m["contracts"][2]["input_schema"].to_string();
    assert!(sig.contains("string or null"), "{sig}");
}

#[test]
fn cli_duplicate_keys_rejected() {
    let payload = "{\"op\":\"clamp_limit\",\"\\u006fp\":\"clamp_limit\",\"input\":{\"limit\":5}}";
    let (ok, _o, err) = run_bin(payload.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
