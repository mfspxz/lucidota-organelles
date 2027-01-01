//! Wave144 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_counterfactual::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-counterfactual"))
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
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave144() {
    let o = handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y","data":{"t":[1,1,0,0],"y":[10,12,4,6]}}),
    )
    .unwrap();
    assert_eq!(o["ate_estimate"], json!(6.0));
    let o = handle_op(
        "refutation",
        &json!({"ate_estimate":6.0,"refutation_passed":true}),
    )
    .unwrap();
    assert_eq!(o["placebo_treatment"], json!(true));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "estimate",
        &json!({"treatment":"t","outcome":"y","data":{"t":[1],"y":[1]},"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op(
        "estimate",
        &json!({"treatment":"t\u{e0100}","outcome":"y","data":{}})
    )
    .is_err());
    assert!(handle_op("estimate", &json!({"treatment":"t","outcome":"y","data":{"t":[1],"y":[1]},"confounders":["age\u{3164}"]})).is_err());
    assert!(handle_op(
        "refutation",
        &json!({"ate_estimate":1,"refutation_passed":true,"methods":["m\u{2800}"]})
    )
    .is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("estimate", &json!({})), "treatment", "missing");
    has(
        &msg(
            "estimate",
            &json!({"treatment":"t","outcome":null,"data":{}}),
        ),
        "outcome",
        "null",
    );
    has(
        &msg(
            "estimate",
            &json!({"treatment":"t","outcome":"y","data":"x"}),
        ),
        "data",
        "string",
    );
    has(
        &msg(
            "estimate",
            &json!({"treatment":"t","outcome":"y","data":{"t":[1],"y":[1]},"confounders":[null]}),
        ),
        "confounders[0]",
        "null",
    );
    has(
        &msg(
            "estimate",
            &json!({"treatment":"t","outcome":"y","data":{"t":[null],"y":[1]}}),
        ),
        "data.t[0]",
        "null",
    );
    has(
        &msg(
            "estimate",
            &json!({"treatment":"t","outcome":"y","data":{"t":null,"y":[1]}}),
        ),
        "data.t",
        "null",
    );
    // Extra columns were ignored even when mistyped (schema declares
    // every data column a number array).
    has(
        &msg(
            "estimate",
            &json!({"treatment":"t","outcome":"y","data":{"t":[1,0],"y":[2,1],"z":"x"}}),
        ),
        "data.z",
        "string",
    );
    has(
        &msg(
            "refutation",
            &json!({"ate_estimate":"6","refutation_passed":true}),
        ),
        "ate_estimate",
        "string",
    );
    has(
        &msg("refutation", &json!({"ate_estimate":6})),
        "refutation_passed",
        "missing",
    );
    has(
        &msg(
            "refutation",
            &json!({"ate_estimate":6,"refutation_passed":null}),
        ),
        "refutation_passed",
        "null",
    );
    has(
        &msg(
            "refutation",
            &json!({"ate_estimate":6,"refutation_passed":true,"methods":[1]}),
        ),
        "methods[0]",
        "number",
    );
}
#[test]
fn non_object_and_core_cancelling_mean() {
    shape_named("estimate");
    // Incremental weighted mean gave -0.5 for [1,1e16,-1e16] (true 1/3).
    let o = handle_op(
        "estimate",
        &json!({"treatment":"t","outcome":"y","data":{"t":[1,1,1,0],"y":[1,1e16,-1e16,0]}}),
    )
    .unwrap();
    let ate = o["ate_estimate"].as_f64().unwrap();
    assert!((ate - 1.0 / 3.0).abs() < 1e-12, "{ate}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "treatment != outcome",
        "canonical unique confounders",
        "10000000 total confounder text",
        "binary 0/1 treatment",
        "equal-length treatment/outcome columns",
        "ate_estimate number or null",
        "integers within 2^53",
        "all data columns validated",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup(
        "refutation",
        "{\"ate_estimate\":6,\"refutation_passed\":true}",
    );
    let (ok, _o, err) = run_bin(br#"{"op":"refutation","input":{"ate_estimate":6,"ate_estimate":7,"refutation_passed":true}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
