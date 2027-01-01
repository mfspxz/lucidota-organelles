//! Wave146 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_kan::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-kan"))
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
    let p = [
        "{\"op\":\"",
        op,
        "\",\"\\u006fp\":\"",
        op,
        "\",\"input\":",
        input,
        "}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave146() {
    let v = handle_op("basis", &json!({"x":[0],"grid":[-1,0,1],"k":3})).unwrap();
    assert_eq!(v["basis"], json!([[0.0, 0.5, 0.5, 0.0]]));
    let v = handle_op("init_layer", &json!({"n_in":1,"n_out":1})).unwrap();
    assert_eq!(v["grid"], json!([-1.0, -0.5, 0.0, 0.5, 1.0]));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("basis", &json!({"x":[0],"grid":[-1,1],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg(
        "basis",
        &json!({"x":[0],"grid":[-1,1],"bogus\u{3164}\u{2800}":1}),
    );
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("basis", &json!({})), "grid", "missing");
    has(&msg("basis", &json!({"grid":null,"x":[0]})), "grid", "null");
    has(
        &msg("basis", &json!({"grid":[-1,"x"],"x":[0]})),
        "grid[1]",
        "string",
    );
    has(&msg("basis", &json!({"grid":[-1,1]})), "x", "missing");
    has(
        &msg("basis", &json!({"grid":[-1,1],"x":[null]})),
        "x[0]",
        "null",
    );
    has(
        &msg("basis", &json!({"grid":[-1,1],"x":[0],"k":null})),
        "k",
        "null",
    );
    has(
        &msg("layer", &json!({"x":[[0]],"grid":[-1,1]})),
        "spline_weights",
        "missing",
    );
    has(&msg("forward", &json!({"x":[[0]]})), "layers", "missing");
    has(
        &msg("forward", &json!({"x":[[0]],"layers":[null]})),
        "layers[0]",
        "null",
    );
    has(&msg("init_layer", &json!({})), "n_in", "missing");
    has(
        &msg("init_layer", &json!({"n_in":1,"n_out":null})),
        "n_out",
        "null",
    );
    has(
        &msg("init_layer", &json!({"grid_size":null})),
        "grid_size",
        "null",
    );
    has(
        &msg("init_layer", &json!({"grid_range":["x",1]})),
        "grid_range[0]",
        "string",
    );
}
#[test]
fn non_object_and_core_cancelling_contrib() {
    shape_named("basis");
    // Contributions [1, 1e16, -1e16] ascending plain sum lost the 1.
    let v = handle_op(
        "layer",
        &json!({"x":[[1,1,1]],
        "spline_weights":[[[1],[1e16],[-1e16]]],"grid":[0,1],"k":1}),
    )
    .unwrap();
    assert!(
        (v["output"][0][0].as_f64().unwrap() - 1.0).abs() < 1e-12,
        "{v}"
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "grid strictly increasing",
        "spline_weights shape",
        "grid_range lo < hi exclusive",
        "integers within 2^53",
        "10000000 work cap",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("basis", "{\"x\":[0],\"grid\":[-1,1]}");
    let (ok, _o, err) = run_bin(br#"{"op":"basis","input":{"x":[0],"x":[1],"grid":[-1,1]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
