//! Wave142 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_liquid_time::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-liquid-time"))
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
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn echo_masked(op: &str) {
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
    let _ = op;
}

#[test]
fn valid_semantics_preserved_wave142() {
    let o = handle_op("sigmoid", &json!({"x":[0.0]})).unwrap();
    assert_eq!(o["y"], json!([0.5]));
    let inp = json!({"x":[0.0],"I":[1.0],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[1.0],"dt":0.1});
    let o = handle_op("step", &inp).unwrap();
    assert!(o["tau_sys"].as_f64().unwrap() > 0.0);
    let o = handle_op(
        "forward",
        &json!({"I_seq":[[1.0],[0.0]],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[1.0]}),
    )
    .unwrap();
    assert_eq!(o["X"].as_array().unwrap().len(), 2);
}
#[test]
fn extended_invisibles_echo() {
    echo_masked("sigmoid");
    let m = msg("sigmoid", &json!({"x":[0.0],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("sigmoid", &json!({}));
    assert!(m.contains("x") && m.contains("missing"), "{m}");
    let m = msg("sigmoid", &json!({"x":null}));
    assert!(m.contains("x") && m.contains("null"), "{m}");
    let m = msg("sigmoid", &json!({"x":[0.0,null]}));
    assert!(m.contains("x[1]") && m.contains("null"), "{m}");
    let m = msg(
        "step",
        &json!({"x":[0.0],"I":[1.0],"W":[[0.0,0.0]],"b":[0.0],"A":[1.0]}),
    );
    assert!(m.contains("tau") && m.contains("missing"), "{m}");
    let m = msg(
        "step",
        &json!({"x":[0.0],"I":[1.0],"W":[[0.0,0.0]],"b":[0.0],"tau":"1","A":[1.0]}),
    );
    assert!(m.contains("tau") && m.contains("string"), "{m}");
    let m = msg(
        "step",
        &json!({"x":[0.0],"I":[1.0],"W":[[0.0,null]],"b":[0.0],"tau":1.0,"A":[1.0]}),
    );
    assert!(m.contains("W[0][1]") && m.contains("null"), "{m}");
    let m = msg(
        "forward",
        &json!({"I_seq":[[1.0]],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[1.0],"x0":null}),
    );
    assert!(m.contains("x0") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_nested_shape_named() {
    shape_named("sigmoid");
    let m = msg(
        "forward",
        &json!({"I_seq":["x"],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[1.0]}),
    );
    assert!(m.contains("I_seq[0]") && m.contains("string"), "{m}");
    let m = msg(
        "step",
        &json!({"x":[0.0],"I":[1.0],"W":[[0.0,0.0]],"b":[0.0],"tau":1.0,"A":[1.0],"dt":null}),
    );
    assert!(m.contains("dt") && m.contains("null"), "{m}");
    let m = msg("sigmoid", &json!({"x":[9007199254740993u64]}));
    assert!(m.contains("x[0]"), "{m}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in [
        "tau > 0 exclusive",
        "dt > 0 exclusive",
        "W is [hidden][hidden+input]",
        "equal non-empty rows",
        "10000000 forward work",
        "legacy x/I validated but ignored",
        "init always rejected",
        "integers within 2^53",
    ] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p = "{\"op\":\"sigmoid\",\"\\u006fp\":\"sigmoid\",\"input\":{\"x\":[0]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let p = "{\"op\":\"sigmoid\",\"input\":{\"x\":[0],\"x\":[1]}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
