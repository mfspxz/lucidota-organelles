//! Wave143 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_shap::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-shap"))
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
    let o = handle_op("kernel_weight", &json!({"subset_size":1,"feature_count":3})).unwrap();
    assert!((o["weight"].as_f64().unwrap() - 1.0 / 6.0).abs() < 1e-12);
    let o = handle_op(
        "mean_abs",
        &json!({"feature_names":["a"],"tensor":[[2,0],[-4,0]]}),
    )
    .unwrap();
    assert_eq!(o["ranked"][0]["mean_abs_shap"], json!(3.0));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "kernel_weight",
        &json!({"subset_size":1,"feature_count":3,"bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    // Extended invisible in a feature name was a distinct identity.
    assert!(handle_op(
        "mean_abs",
        &json!({"feature_names":["a\u{e0100}"],"tensor":[[1,0]]})
    )
    .is_err());
    assert!(handle_op(
        "mean_abs",
        &json!({"feature_names":["a\u{3164}"],"tensor":[[1,0]]})
    )
    .is_err());
}
#[test]
fn missing_null_mistyped_distinct() {
    let m = msg("kernel_weight", &json!({}));
    assert!(m.contains("feature_count") && m.contains("missing"), "{m}");
    let m = msg(
        "kernel_weight",
        &json!({"subset_size":null,"feature_count":3}),
    );
    assert!(m.contains("subset_size") && m.contains("null"), "{m}");
    let m = msg(
        "kernel_weight",
        &json!({"subset_size":1,"feature_count":"3"}),
    );
    assert!(m.contains("feature_count") && m.contains("string"), "{m}");
    let m = msg(
        "exact_shapley",
        &json!({"values":[0,1],"feature_index":null,"feature_count":1}),
    );
    assert!(m.contains("feature_index") && m.contains("null"), "{m}");
    let m = msg(
        "mean_abs",
        &json!({"feature_names":[null],"tensor":[[1,0]]}),
    );
    assert!(m.contains("feature_names[0]") && m.contains("null"), "{m}");
    let m = msg(
        "mean_abs",
        &json!({"feature_names":["a"],"tensor":[[null,0]]}),
    );
    assert!(m.contains("tensor[0][0]") && m.contains("null"), "{m}");
}
#[test]
fn non_object_and_core_kernel_overflow() {
    shape_named("kernel_weight");
    let m = msg("mean_abs", &json!({"feature_names":["a"],"tensor":["x"]}));
    assert!(m.contains("tensor[0]") && m.contains("string"), "{m}");
    // Pin: mid-range kernel weight at f=170 is finite ~1.3e-52
    // (factorial ratio does not overflow for valid f<=170).
    let o = handle_op(
        "kernel_weight",
        &json!({"subset_size":84,"feature_count":170}),
    )
    .unwrap();
    let w = o["weight"].as_f64().unwrap();
    assert!(w > 1e-52 && w < 2e-52, "{w}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "subset_size < feature_count",
        "2^feature_count",
        "canonical feature_names",
        "unique feature_names",
        "10000000 total feature-name text",
        "tree_tensor always rejected",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("kernel_weight", "{\"subset_size\":1,\"feature_count\":3}");
    let (ok, _o, err) = run_bin(
        br#"{"op":"kernel_weight","input":{"subset_size":1,"subset_size":2,"feature_count":3}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
}
