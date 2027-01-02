//! Wave151 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_ltc::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ltc"))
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
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn invisible_echo(good_op: &str, good: serde_json::Value) {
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
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = good.clone();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(good_op, &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
fn non_object(op: &str) {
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
fn manifest_check(needles: &[&str]) {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn dup_check(valid: &str, dup_input: &str) {
    let p = [
        "{\"op\":\"",
        valid,
        "\",\"\\u006fp\":\"",
        valid,
        "\",\"input\":{}}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(dup_input.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

fn weights() -> serde_json::Value {
    json!({"Wx_f":[[0.0]],"WI_f":[[0.0]],"b_f":[0.0],
           "Wx_tau":[[0.0]],"WI_tau":[[0.0]],"b_tau":[0.0]})
}
fn valid() -> serde_json::Value {
    json!({"text":"hello","dim":4})
}
#[test]
fn valid_semantics_preserved_wave151() {
    let v = handle_op("feature_hash", &valid()).unwrap();
    assert_eq!(v["vector"].as_array().unwrap().len(), 4);
    let v = handle_op(
        "step",
        &json!({"x":[0.0],"I":[0.0],"dt":0.1,"weights":weights()}),
    )
    .unwrap();
    assert!((v["x"][0].as_f64().unwrap() - 0.09803921568627451).abs() < 1e-12);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("feature_hash", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        assert!(
            handle_op("feature_hash", &json!({"text":"x","seed":bad})).is_err(),
            "{bad:?} seed accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("feature_hash", &json!({})), "text", "missing");
    has(&msg("feature_hash", &json!({"text":null})), "text", "null");
    has(
        &msg("feature_hash", &json!({"text":"x","dim":null})),
        "dim",
        "null",
    );
    has(
        &msg("feature_hash", &json!({"text":"x","seed":null})),
        "seed",
        "null",
    );
    has(&msg("evidence_intensity", &json!({})), "states", "missing");
    has(
        &msg("evidence_intensity", &json!({"states":null})),
        "states",
        "null",
    );
    has(
        &msg("evidence_intensity", &json!({"states":[null]})),
        "states[0]",
        "null",
    );
    has(
        &msg("evidence_intensity", &json!({"states":[[null]]})),
        "states[0][0]",
        "null",
    );
    has(
        &msg("step", &json!({"x":[0.0],"I":[0.0],"weights":weights()})),
        "dt",
        "missing",
    );
    has(
        &msg(
            "step",
            &json!({"x":[0.0],"I":[0.0],"dt":null,"weights":weights()}),
        ),
        "dt",
        "null",
    );
    has(
        &msg("step", &json!({"x":[0.0],"I":[0.0],"dt":0.1})),
        "weights",
        "missing",
    );
    has(
        &msg(
            "step",
            &json!({"x":[0.0],"I":[0.0],"dt":0.1,"weights":null}),
        ),
        "weights",
        "null",
    );
    has(
        &msg("sequence", &json!({"weights":weights()})),
        "sequence",
        "missing",
    );
    has(
        &msg("sequence", &json!({"sequence":null,"weights":weights()})),
        "sequence",
        "null",
    );
    has(
        &msg(
            "sequence",
            &json!({"sequence":[],"weights":weights(),"dt_scale":null}),
        ),
        "dt_scale",
        "null",
    );
}
#[test]
fn non_object_and_core_decreasing_sequence_time() {
    non_object("feature_hash");
    // Decreasing timestamps silently froze the cell (dt<=0 no-op).
    has(
        &msg(
            "sequence",
            &json!({"sequence":[[1.0,[0.0]],[0.0,[0.0]]],
                                  "weights":weights()}),
        ),
        "sequence",
        "non-decreasing",
    );
    assert!(handle_op(
        "sequence",
        &json!({"sequence":[[0.0,[0.0]],[0.0,[0.0]]],"weights":weights()})
    )
    .is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "dim in [0, 1024]",
        "seed non-blank unpadded <=4096 no invisible/control",
        "sequence timestamps non-decreasing",
        "hidden_size <= 512",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "feature_hash",
        r#"{"op":"feature_hash","input":{"text":"x","text":"x"}}"#,
    );
}
