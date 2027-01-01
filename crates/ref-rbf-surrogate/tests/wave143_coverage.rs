//! Wave143 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_rbf_surrogate::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rbf-surrogate"))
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
    assert_eq!(
        handle_op("gaussian", &json!({"r":0})).unwrap()["value"],
        json!(1.0)
    );
    assert_eq!(
        handle_op("euclidean", &json!({"a":[0,0],"b":[3,4]})).unwrap()["distance"],
        json!(5.0)
    );
    let o = handle_op(
        "fit_predict",
        &json!({"points":[[0],[1]],"values":[1,2],"queries":[[0]]}),
    )
    .unwrap();
    assert!((o["predictions"][0].as_f64().unwrap() - 1.0).abs() < 1e-6);
}
#[test]
fn extended_invisibles_echo() {
    echo_masked();
    let m = msg("gaussian", &json!({"r":0,"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("gaussian", &json!({}));
    assert!(m.contains("r") && m.contains("missing"), "{m}");
    let m = msg("gaussian", &json!({"r":null}));
    assert!(m.contains("r") && m.contains("null"), "{m}");
    let m = msg("gaussian", &json!({"r":"1"}));
    assert!(m.contains("r") && m.contains("string"), "{m}");
    let m = msg("euclidean", &json!({"a":[0,null],"b":[0,0]}));
    assert!(m.contains("a[1]") && m.contains("null"), "{m}");
    let m = msg(
        "fit_predict",
        &json!({"points":[[0]],"values":[1],"queries":[[0]],"epsilon":null}),
    );
    assert!(m.contains("epsilon") && m.contains("null"), "{m}");
    let m = msg(
        "grid_search",
        &json!({"points":[[0]],"values":[1],"candidates":[[0]],"minimize":"x"}),
    );
    assert!(m.contains("minimize") && m.contains("string"), "{m}");
}
#[test]
fn non_object_and_core_predict_overflow() {
    shape_named("gaussian");
    let m = msg("euclidean", &json!({"a":"x","b":[0]}));
    assert!(m.contains("a") && m.contains("string"), "{m}");
    let m = msg("solve_linear", &json!({"a":[[1,null]],"b":[1]}));
    assert!(m.contains("a[0][1]") && m.contains("null"), "{m}");
    let m = msg(
        "fit_predict",
        &json!({"points":["x"],"values":[1],"queries":[[0]]}),
    );
    assert!(m.contains("points[0]") && m.contains("string"), "{m}");
    // Cancelling huge weights: plain predict sum overflowed to inf
    // although the prediction itself is finite (~1e308).
    let o = handle_op(
        "fit_predict",
        &json!({
        "points":[[0,0],[1,0],[0.5,0.8660254037844386]],
        "values":[1e308,1e308,9.998000099996666e307],
        "queries":[[0.5,0.2886751345948129]],"epsilon":0.01}),
    )
    .unwrap();
    let p = o["predictions"][0].as_f64().unwrap();
    assert!(p > 9e307 && p < 1.1e308, "{p}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "epsilon > 0 exclusive",
        "ridge >= 0",
        "integers within 2^53",
        "10000000 fit work",
        "rectangular",
        "queries non-empty",
        "candidates non-empty",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("gaussian", "{\"r\":0}");
    let (ok, _o, err) = run_bin(br#"{"op":"gaussian","input":{"r":0,"r":1}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
