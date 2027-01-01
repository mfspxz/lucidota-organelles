//! Wave139 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_temporal_motifs::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-temporal-motifs"))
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
    let o = handle_op(
        "sessionize",
        &json!({"events":[{"t":0},{"t":10}],"gap_seconds":5}),
    )
    .unwrap();
    assert_eq!(o["n_sessions"], json!(2));
    let o = handle_op(
        "bursts",
        &json!({"events":[{"type":"a"},{"type":"a"},{"type":"b"}]}),
    )
    .unwrap();
    assert_eq!(o["bursts"][0]["key"], json!("a"));
    let o = handle_op(
        "motifs",
        &json!({"sessions":[[{"type":"a"}],[{"type":"a"}]]}),
    )
    .unwrap();
    assert_eq!(o["motifs"][0]["support"], json!(2));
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
    // Extended-invisible lookalike event key value minted beside plain.
    let e = handle_op("bursts", &json!({"events":[{"type":"a\u{e0100}"}]})).unwrap_err();
    assert!(e.message.contains("events[0]"), "{}", e.message);
    let e = handle_op("bursts", &json!({"events":[],"key":"k\u{3164}"})).unwrap_err();
    assert!(e.message.contains("key"), "{}", e.message);
}

#[test]
fn missing_null_mistyped_distinct() {
    let e = handle_op("sessionize", &json!({})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains("events"),
        "{}",
        e.message
    );
    let e = handle_op("sessionize", &json!({"events":null})).unwrap_err();
    assert!(
        e.message.contains("events") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("sessionize", &json!({"events":[{}]})).unwrap_err();
    assert!(
        e.message.contains("events[0].t") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op("sessionize", &json!({"events":[{"t":null}]})).unwrap_err();
    assert!(
        e.message.contains("events[0].t") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("sessionize", &json!({"events":[{"t":"x"}]})).unwrap_err();
    assert!(
        e.message.contains("events[0].t") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op("sessionize", &json!({"events":[],"gap_seconds":null})).unwrap_err();
    assert!(
        e.message.contains("gap_seconds") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("bursts", &json!({"events":[{}]})).unwrap_err();
    assert!(
        e.message.contains("events[0]") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op("motifs", &json!({"sessions":[[{"type":null}]]})).unwrap_err();
    assert!(
        e.message.contains("sessions[0][0]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("motifs", &json!({"sessions":[],"min_support":null})).unwrap_err();
    assert!(
        e.message.contains("min_support") && e.message.contains("null"),
        "{}",
        e.message
    );
}

#[test]
fn non_object_shape_named() {
    shape_named("sessionize");
}

#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let m = serde_json::to_value(manifest()).unwrap();
    let sess = m["contracts"][0]["input_schema"].to_string();
    assert!(sess.contains("1800"), "{sess}");
    let motifs = m["contracts"][2]["input_schema"].to_string();
    assert!(motifs.contains("\"default\":2"), "{motifs}");
}

#[test]
fn cli_duplicate_keys_rejected() {
    let payload = "{\"op\":\"bursts\",\"\\u006fp\":\"bursts\",\"input\":{\"events\":[]}}";
    let (ok, _o, err) = run_bin(payload.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
