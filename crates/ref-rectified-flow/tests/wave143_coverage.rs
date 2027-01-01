//! Wave143 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_rectified_flow::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rectified-flow"))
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
fn echo_masked() {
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
}
fn schema_needles(needles: &[&str]) {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn cli_dup(op: &str, input: &str) {
    let p = format!("{{\"op\":\"{op}\",\"\\u006fp\":\"{op}\",\"input\":{input}}}");
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

#[test]
fn valid_semantics_preserved_wave143() {
    let o = handle_op("interpolant", &json!({"x0":[[0]],"x1":[[10]],"t":[0.5]})).unwrap();
    assert_eq!(o["x_t"], json!([[5.0]]));
    let o = handle_op("euler", &json!({"x0":[1],"A":[[0]],"steps":2})).unwrap();
    assert_eq!(o["trajectory"], json!([[1.0], [1.0], [1.0]]));
    let o = handle_op("straightness", &json!({"trajectory":[[0],[1],[2]]})).unwrap();
    assert_eq!(o["straightness"], json!(1.0));
}
#[test]
fn extended_invisibles_echo() {
    echo_masked();
    let m = msg("target", &json!({"x0":[[0]],"x1":[[1]],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("interpolant", &json!({}));
    assert!(m.contains("x0") && m.contains("missing"), "{m}");
    let m = msg("interpolant", &json!({"x0":null,"x1":[[1]],"t":[0]}));
    assert!(m.contains("x0") && m.contains("null"), "{m}");
    let m = msg("interpolant", &json!({"x0":[[null]],"x1":[[1]],"t":[0]}));
    assert!(m.contains("x0[0][0]") && m.contains("null"), "{m}");
    let m = msg("interpolant", &json!({"x0":[[0]],"x1":[[1]],"t":[null]}));
    assert!(m.contains("t[0]") && m.contains("null"), "{m}");
    let m = msg("euler", &json!({"x0":[1],"A":[[0]],"steps":null}));
    assert!(m.contains("steps") && m.contains("null"), "{m}");
    let m = msg("euler", &json!({"x0":[1],"A":[[0]],"c":[null]}));
    assert!(m.contains("c[0]") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_core_velocity_overflow() {
    shape_named("interpolant");
    let m = msg("target", &json!({"x0":[[0]],"x1":["x"]}));
    assert!(m.contains("x1[0]") && m.contains("string"), "{m}");
    let m = msg("straightness", &json!({"trajectory":[[0],null]}));
    assert!(m.contains("trajectory[1]") && m.contains("null"), "{m}");
    // Sorted-abs velocity sum still overflowed on cancelling huge
    // terms (9e307+9e307-1.7e308) although v=1e307 is finite.
    let o = handle_op(
        "euler",
        &json!({"x0":[9e307,9e307,-1.7e308],
        "A":[[1,1,1],[0,0,0],[0,0,0]],"steps":10}),
    )
    .unwrap();
    let last = o["trajectory"].as_array().unwrap().last().unwrap()[0]
        .as_f64()
        .unwrap();
    assert!(last > 1.0e308 && last < 1.2e308, "{last}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "integers within 2^53",
        "identical shape",
        "steps default 10",
        "trajectory at least two points",
        "sample_t always rejected",
        "length must match x0",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("target", "{\"x0\":[[0]],\"x1\":[[1]]}");
    let (ok, _o, err) = run_bin(br#"{"op":"target","input":{"x0":[[0]],"x0":[[1]],"x1":[[1]]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
