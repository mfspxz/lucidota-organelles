//! Wave140 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_beta_record_linkage::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-beta-record-linkage"))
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

#[test]
fn valid_semantics_preserved_wave140() {
    let o = handle_op(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":1,"nonmatches":1}),
    )
    .unwrap();
    assert_eq!(o["posterior_mean"], json!(0.5));
    let o = handle_op(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":"f","m":0.9,"u":0.1,"agree":true}]}),
    )
    .unwrap();
    assert!((o["fields"][0]["likelihood_ratio"].as_f64().unwrap() - 9.0).abs() < 1e-12);
}
#[test]
fn extended_invisibles_identity_rejected() {
    for bad in ["f\u{e0100}", "f\u{3164}", "f\u{2800}"] {
        let m = msg(
            "evidence",
            &json!({"alpha":1,"beta":1,"fields":[{"name":bad,"m":0.9,"u":0.1,"agree":true}]}),
        );
        assert!(m.contains("fields[0].name"), "{m}");
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    assert!(msg("posterior", &json!({"beta":1,"matches":1,"nonmatches":1})).contains("missing"));
    let m = msg(
        "posterior",
        &json!({"alpha":null,"beta":1,"matches":1,"nonmatches":1}),
    );
    assert!(m.contains("alpha") && m.contains("null"), "{m}");
    let m = msg(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":"x","nonmatches":1}),
    );
    assert!(m.contains("matches") && m.contains("string"), "{m}");
    let m = msg(
        "posterior",
        &json!({"alpha":1,"beta":1,"matches":1,"nonmatches":1,"level":null}),
    );
    assert!(m.contains("level") && m.contains("null"), "{m}");
    let m = msg(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":"f","u":0.1,"agree":true}]}),
    );
    assert!(m.contains("fields[0].m") && m.contains("missing"), "{m}");
    let m = msg(
        "evidence",
        &json!({"alpha":1,"beta":1,"fields":[{"name":"f","m":0.9,"u":0.1,"agree":null}]}),
    );
    assert!(m.contains("fields[0].agree") && m.contains("null"), "{m}");
    let m = msg("evidence", &json!({"alpha":1,"beta":1,"fields":["x"]}));
    assert!(m.contains("fields[0]") && m.contains("string"), "{m}");
}
#[test]
fn non_object_shape_named() {
    shape_named("posterior");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    assert!(
        s.contains("> 0") && s.contains("(0,1)") && s.contains("together"),
        "{s}"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    let p="{\"op\":\"posterior\",\"\\u006fp\":\"posterior\",\"input\":{\"alpha\":1,\"beta\":1,\"matches\":1,\"nonmatches\":1}}";
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
