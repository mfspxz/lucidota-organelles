//! Wave139 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ttt_linear::{handle_op, manifest};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ttt-linear"))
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
    let o = handle_op("loss", &json!({"W":[[1,0],[0,1]],"x":[1,2]})).unwrap();
    assert_eq!(o["loss"], json!(0.0));
    let o = handle_op("step", &json!({"W":[[1,0],[0,1]],"x":[1,2],"eta":0})).unwrap();
    assert_eq!(o["W"], json!([[1.0, 0.0], [0.0, 1.0]]));
    let o = handle_op("sequence", &json!({"W0":[[1]],"x_seq":[[2]],"eta":0})).unwrap();
    assert_eq!(o["H"], json!([[2.0]]));
}

#[test]
fn extended_invisibles_masked_and_echo_marked() {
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
    let mut v = json!({"W":[[1]],"x":[1]});
    v["bogus\u{e0100}"] = json!(1);
    let e = handle_op("loss", &v).unwrap_err();
    assert!(!e.message.contains('\u{e0100}'), "leaked: {:?}", e.message);
}

#[test]
fn missing_null_mistyped_distinct() {
    let e = handle_op("loss", &json!({"x":[1]})).unwrap_err();
    assert!(
        e.message.contains("missing") && e.message.contains('W'),
        "{}",
        e.message
    );
    let e = handle_op("loss", &json!({"W":null,"x":[1]})).unwrap_err();
    assert!(
        e.message.contains('W') && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("loss", &json!({"W":[[1,"x"]],"x":[1,2]})).unwrap_err();
    assert!(
        e.message.contains("W[0][1]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op("loss", &json!({"W":[[1]],"x":[null]})).unwrap_err();
    assert!(
        e.message.contains("x[0]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("loss", &json!({"W":[[1]],"x":[1],"eta":null})).unwrap_err();
    assert!(
        e.message.contains("eta") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("loss", &json!({"W":[[1]],"x":[1],"target":["x"]})).unwrap_err();
    assert!(
        e.message.contains("target[0]") && e.message.contains("string"),
        "{}",
        e.message
    );
    let e = handle_op("sequence", &json!({"W0":[[1]],"x_seq":[[1],[null]]})).unwrap_err();
    assert!(
        e.message.contains("x_seq[1][0]") && e.message.contains("null"),
        "{}",
        e.message
    );
    // Integer beyond 2^53 named, not rounded.
    let e = handle_op("loss", &json!({"W":[[9007199254740993u64]],"x":[1]})).unwrap_err();
    assert!(
        e.message.contains("W[0][0]") && e.message.contains("2^53"),
        "{}",
        e.message
    );
}

#[test]
fn non_object_shape_named() {
    shape_named("loss");
}

#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let m = serde_json::to_value(manifest()).unwrap();
    let loss = m["contracts"][0]["input_schema"].to_string();
    assert!(
        loss.contains("100000 total") && loss.contains("2^53"),
        "{loss}"
    );
    let seq = m["contracts"][4]["input_schema"].to_string();
    assert!(seq.contains("10000000"), "{seq}");
}

#[test]
fn cli_duplicate_keys_rejected() {
    let payload = "{\"op\":\"loss\",\"\\u006fp\":\"loss\",\"input\":{\"W\":[[1]],\"x\":[1]}}";
    let (ok, _o, err) = run_bin(payload.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
