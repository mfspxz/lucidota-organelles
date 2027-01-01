//! Wave147 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_state_space::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-state-space"))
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
fn valid_semantics_preserved_wave147() {
    let v = handle_op(
        "step",
        &json!({"h":[1,1],"x":[1],"A":[[1,0],[0,1]],"B":[[1],[0]],"C":[[1,1]]}),
    )
    .unwrap();
    assert_eq!(v["h_new"], json!([2.0, 1.0]));
    assert_eq!(v["y"], json!([3.0]));
    let v = handle_op(
        "verify_duality",
        &json!({"x_seq":[[1],[0]],"A":[[1]],"B":[[1]],"C":[[1]]}),
    )
    .unwrap();
    assert_eq!(v["passed"], json!(true), "{v}");
    assert_eq!(v["max_err"], json!(0.0));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "step",
        &json!({"h":[1],"x":[1],"A":[[1]],"B":[[1]],"C":[[1]],"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg("step", &json!({"bogus\u{3164}\u{2800}":1}));
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("step", &json!({})), "h", "missing");
    has(&msg("step", &json!({"h":null})), "h", "null");
    has(&msg("step", &json!({"h":"x"})), "h", "string");
    has(&msg("step", &json!({"h":[1,null]})), "h[1]", "null");
    has(
        &msg(
            "step",
            &json!({"h":[1],"x":[1],"A":[[null]],"B":[[1]],"C":[[1]]}),
        ),
        "A[0][0]",
        "null",
    );
    has(
        &msg(
            "step",
            &json!({"h":[1],"x":[1],"A":[null],"B":[[1]],"C":[[1]]}),
        ),
        "A[0]",
        "null",
    );
    has(
        &msg(
            "sequential",
            &json!({"x_seq":[[1]],"A":[[1]],"B":[[1]],"C":[[1]],"h0":null}),
        ),
        "h0",
        "null",
    );
    has(
        &msg(
            "verify_duality",
            &json!({"x_seq":[[1]],"A":[[1]],"B":[[1]],"C":[[1]],"tol":null}),
        ),
        "tol",
        "null",
    );
    has(
        &msg(
            "verify_duality",
            &json!({"x_seq":[[1]],"A":[[1]],"B":[[1]],"C":[[1]],"tol":"x"}),
        ),
        "tol",
        "string",
    );
    has(
        &msg(
            "parallel",
            &json!({"x_seq":[[null]],"A_seq":[[[1]]],"B_seq":[[[1]]],"C_seq":[[[1]]]}),
        ),
        "x_seq[0][0]",
        "null",
    );
    has(
        &msg(
            "semiseparable",
            &json!({"A_seq":[[[null]]],"B_seq":[[[1]]],"C_seq":[[[1]]]}),
        ),
        "A_seq[0][0][0]",
        "null",
    );
}
#[test]
fn non_object_and_core_cancelling_dot() {
    shape_named("step");
    // Dot terms [1, 1e16, -1e16] ascending plain sum lost the 1.
    let v = handle_op(
        "step",
        &json!({"h":[1,1,1],"x":[0],
        "A":[[1,1e16,-1e16],[0,1,0],[0,0,1]],"B":[[0],[0],[0]],"C":[[1,0,0]]}),
    )
    .unwrap();
    assert!((v["h_new"][0].as_f64().unwrap() - 1.0).abs() < 1e-12, "{v}");
    assert!((v["y"][0].as_f64().unwrap() - 1.0).abs() < 1e-12, "{v}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "integers within 2^53",
        "10000000 work cap",
        "tol >= 0",
        "h0 default zero",
        "A square B/C share state dim",
        "semiseparable B state x 1 and C 1 x state",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup(
        "step",
        "{\"h\":[1],\"x\":[1],\"A\":[[1]],\"B\":[[1]],\"C\":[[1]]}",
    );
    let (ok, _o, err) = run_bin(
        br#"{"op":"step","input":{"h":[1],"h":[2],"x":[1],"A":[[1]],"B":[[1]],"C":[[1]]}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
}
