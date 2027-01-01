//! Wave146 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_tropical_maxplus::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-tropical-maxplus"))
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
    let v = handle_op(
        "t_ops",
        &json!({"A":[[1,null],[0,2]],"B":[[3,0],[1,1]],"coeffs":[0,1],"x":[2]}),
    )
    .unwrap();
    assert_eq!(v["t_add"], json!([3.0, 0.0, 1.0, 2.0]));
    assert_eq!(v["t_polyval"], json!([3.0]));
    let v = handle_op(
        "linear_regions",
        &json!({"W":[1,-1],"b":[0,0],"x_range":[-2,2]}),
    )
    .unwrap();
    assert_eq!(v["breakpoints"], json!([0.0]));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "linear_regions",
        &json!({"W":[1],"b":[0],"x_range":[-1,1],"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg(
        "network_eval",
        &json!({"x":[0],"layers":[{"W":[[1]],"b":[0],"bogus\u{3164}\u{2800}":1}]}),
    );
    assert!(
        !m.contains('\u{3164}') && !m.contains('\u{2800}') && m.contains("bogus"),
        "{m}"
    );
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("t_ops", &json!({})), "A", "missing");
    has(&msg("t_ops", &json!({"A":null})), "A", "null");
    has(
        &msg(
            "t_ops",
            &json!({"A":[["x"]],"B":[[0]],"coeffs":[0],"x":[0]}),
        ),
        "A[0][0]",
        "string",
    );
    has(&msg("t_ops", &json!({"A":[[0]]})), "B", "missing");
    has(
        &msg(
            "t_ops",
            &json!({"A":[[0]],"B":[[0]],"coeffs":[0,"x"],"x":[0]}),
        ),
        "coeffs[1]",
        "string",
    );
    has(
        &msg("t_ops", &json!({"A":[[0]],"B":[[0]],"coeffs":[0]})),
        "x",
        "missing",
    );
    has(&msg("network_eval", &json!({})), "x", "missing");
    has(&msg("network_eval", &json!({"x":[0]})), "layers", "missing");
    has(
        &msg("network_eval", &json!({"x":[0],"layers":[null]})),
        "layers[0]",
        "null",
    );
    has(
        &msg("network_eval", &json!({"x":[0],"layers":[{}]})),
        "W",
        "missing",
    );
    has(
        &msg(
            "network_eval",
            &json!({"x":[0],"layers":[{"W":null,"b":[0]}]}),
        ),
        "W",
        "null",
    );
    has(&msg("linear_regions", &json!({})), "W", "missing");
    has(
        &msg(
            "linear_regions",
            &json!({"W":[1],"b":[0],"x_range":[null,1]}),
        ),
        "x_range[0]",
        "null",
    );
    has(
        &msg(
            "verify_bound",
            &json!({"layers":[{"W":[[1]],"b":[0]}],"x_min":0,"x_max":1}),
        ),
        "y_bound",
        "missing",
    );
}
#[test]
fn non_object_and_core_multilayer_overflow_cancel() {
    shape_named("t_ops");
    // Layer 1 true h = 3.4e308 (overflowed to inf); layer 2 subtracts
    // 1.7e308 via its weight, true output 1.7e308 finite. Was rejected.
    let v = handle_op(
        "network_eval",
        &json!({"x":[1.7e308],"layers":[
        {"W":[[1.7e308]],"b":[0]},
        {"W":[[-1.7e308]],"b":[0]}]}),
    )
    .unwrap();
    let got = v["output"][0].as_f64().unwrap();
    assert!((got / 1.7e308 - 1.0).abs() < 1e-12, "{v}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "null means -inf",
        "A and B same shape",
        "integers within 2^53",
        "10000000 work cap",
        "x_range lo <= hi",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("linear_regions", "{\"W\":[1],\"b\":[0],\"x_range\":[-1,1]}");
    let (ok, _o, err) =
        run_bin(br#"{"op":"linear_regions","input":{"W":[1],"W":[2],"b":[0],"x_range":[-1,1]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
