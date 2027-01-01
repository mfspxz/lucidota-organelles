//! Wave138 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_model_pool::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-model-pool"))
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
fn valid_semantics_preserved_wave138() {
    let o = handle_op("tiers", &json!({})).unwrap();
    assert_eq!(o["tiers"][0]["name"], "qwen-0.5b");
    let o = handle_op("simulate", &json!({"actions":[{"action":"load","model":"qwen-0.5b"},{"action":"is_loaded","model":"qwen-0.5b"}]})).unwrap();
    assert_eq!(o["results"][1]["is_loaded"], true);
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
    let mut v = json!({});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("tiers", &v).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "field invisible leaked: {:?}",
        e.message
    );
    // extended-invisible model name minted a lookalike resident
    let e = handle_op("simulate", &json!({"actions":[{"action":"load","model":{"name":"m\u{e0100}","ram_mb":10,"tier":"T1"}}]})).unwrap_err();
    assert!(e.message.contains("actions[0].model"), "{}", e.message);
}

#[test]
fn missing_null_mistyped_errors_distinct() {
    let missing = handle_op("simulate", &json!({})).unwrap_err();
    let null = handle_op("simulate", &json!({"actions":null})).unwrap_err();
    let mistyped = handle_op("simulate", &json!({"actions":42})).unwrap_err();
    assert!(
        missing.message.contains("missing") && missing.message.contains("actions"),
        "{}",
        missing.message
    );
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("number"), "{}", mistyped.message);
    // element index+type
    let e = handle_op("simulate", &json!({"actions":[{"model":"qwen-0.5b"}]})).unwrap_err();
    assert!(
        e.message.contains("actions[0].action") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op("simulate", &json!({"actions":[{"action":"load"}]})).unwrap_err();
    assert!(
        e.message.contains("actions[0].model") && e.message.contains("missing"),
        "{}",
        e.message
    );
    let e = handle_op(
        "simulate",
        &json!({"actions":[{"action":null,"model":"qwen-0.5b"}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("actions[0].action") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("simulate", &json!({"actions":[42]})).unwrap_err();
    assert!(
        e.message.contains("actions[0]") && e.message.contains("number"),
        "{}",
        e.message
    );
    let e = handle_op(
        "simulate",
        &json!({"actions":[{"action":"load","model":42}]}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("actions[0].model") && e.message.contains("number"),
        "{}",
        e.message
    );
    // optional ceiling distinct
    let e = handle_op("simulate", &json!({"actions":[],"ram_ceiling_mb":null})).unwrap_err();
    assert!(
        e.message.contains("ram_ceiling_mb") && e.message.contains("null"),
        "{}",
        e.message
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
    let model =
        &m.contracts[1].input_schema["properties"]["actions"]["items"]["properties"]["model"];
    assert!(
        model["description"].as_str().unwrap_or("").contains("T1"),
        "model untyped/undeclared: {model}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/model-pool.v1.json");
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
        &br#"{"op":"tiers","op":"tiers","input":{}}"#[..],
        &br#"{"op":"simulate","input":{"actions":[],"actions":[]}}"#[..],
        &br#"{"op":"simulate","input":{"actions":[{"action":"load","action":"load","model":"qwen-0.5b"}]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"tiers","input":{}}"#);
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
        let e = handle_op("tiers", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(shape),
            "shape {shape} not named: {}",
            e.message
        );
    }
}
