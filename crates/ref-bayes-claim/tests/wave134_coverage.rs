//! Wave134 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_bayes_claim::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bayes-claim"))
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
fn valid_semantics_preserved_wave134() {
    let o = handle_op(
        "update",
        &json!({"id":"c","posterior":0.5,"evidence_id":"e1","likelihood_ratio":3.0}),
    )
    .unwrap();
    assert_eq!(o["posterior"], json!(0.75));
    assert_eq!(o["evidence_ids"], json!(["e1"]));
    assert!(handle_op("llr", &json!({"claim_id":"c"})).is_err());
}

#[test]
fn extended_invisibles_masked_and_echo_marked() {
    let op = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    let mut v = json!({"id":"c","posterior":0.5,"evidence_id":"e1","likelihood_ratio":1.0});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("update", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let base = json!({"id":"c","posterior":0.5,"evidence_id":"e1","likelihood_ratio":1.0});
    let mut v = base.clone();
    v.as_object_mut().unwrap().remove("posterior");
    let missing = handle_op("update", &v).unwrap_err();
    let mut v = base.clone();
    v["posterior"] = json!(null);
    let null = handle_op("update", &v).unwrap_err();
    let mut v = base.clone();
    v["posterior"] = json!("x");
    let mistyped = handle_op("update", &v).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("posterior"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let mut v = base.clone();
    v["evidence_ids"] = json!(["a", null]);
    let e = handle_op("update", &v).unwrap_err();
    assert!(
        e.message.contains("evidence_ids[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    // extended-invisible identity must not mint a lookalike beside plain id
    let mut v = base.clone();
    v["evidence_id"] = json!("e1\u{e0100}");
    assert!(
        handle_op("update", &v).is_err(),
        "extended-invisible evidence_id accepted"
    );
    let mut v = base;
    v["id"] = json!("c\u{3164}");
    assert!(
        handle_op("update", &v).is_err(),
        "extended-invisible id accepted"
    );
}

#[test]
fn manifest_mutation_class_schema_and_file_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "{}",
            c.op
        );
    }
    let node = &m.contracts[0].input_schema["properties"]["id"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("canonical"),
        "handler bound undeclared: {node}"
    );
    let node = &m.contracts[0].input_schema["properties"]["likelihood_ratio"];
    assert!(
        node["description"]
            .as_str()
            .unwrap_or("")
            .contains("finite"),
        "lr bound undeclared: {node}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/bayes-claim.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    for input in [
        &br#"{"op":"update","op":"update","input":{"id":"c","posterior":0.5,"evidence_id":"e1","likelihood_ratio":1}}"#[..],
        &br#"{"op":"update","input":{"id":"c","posterior":0.5,"posterior":0.6,"evidence_id":"e1","likelihood_ratio":1}}"#[..],
        &br#"{"op":"update","input":{"id":"c","posterior":0.5,"posteri\u006fr":0.6,"evidence_id":"e1","likelihood_ratio":1}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"update","input":{"id":"c","posterior":0.5,"evidence_id":"e1","likelihood_ratio":1}}"#);
    assert!(ok, "{out}");
}

#[test]
fn non_object_input_shape_named() {
    for (v, shape) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(42), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("update", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
