//! Wave150 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_perceptual_rbf::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-perceptual-rbf"))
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

#[test]
fn valid_semantics_preserved_wave150() {
    assert_eq!(
        handle_op("phash", &json!({"values":[0,10]})).unwrap()["phash"],
        json!("1")
    );
    assert_eq!(
        handle_op("hamming", &json!({"a":0,"b":3})).unwrap()["distance"],
        json!(2)
    );
    assert_eq!(
        handle_op("euclidean", &json!({"a":[0,0],"b":[3,4]})).unwrap()["distance"],
        json!(5.0)
    );
    assert_eq!(
        handle_op("kernel", &json!({"xs":[[0],[0]],"hs":[0,0]})).unwrap()["kernel"],
        json!([[1.0, 1.0], [1.0, 1.0]])
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("phash", json!({"values":[0]}));
    for bad in [
        "text/html\u{e0100}",
        "text\u{3164}/html",
        "text/html\u{2800}",
    ] {
        assert!(
            handle_op("signal_scores", &json!({"size":100,"mime":bad})).is_err(),
            "{bad:?} accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("phash", &json!({})), "values", "missing");
    has(&msg("phash", &json!({"values":null})), "values", "null");
    has(
        &msg("phash", &json!({"values":[0,null]})),
        "values[1]",
        "null",
    );
    has(&msg("hamming", &json!({"a":0})), "b", "missing");
    has(&msg("hamming", &json!({"a":null,"b":0})), "a", "null");
    has(&msg("kernel", &json!({"xs":[[0]]})), "hs", "missing");
    has(
        &msg("kernel", &json!({"xs":[[0]],"hs":[null]})),
        "hs[0]",
        "null",
    );
    has(&msg("solve_linear", &json!({"A":[[1]]})), "b", "missing");
    has(
        &msg("solve_linear", &json!({"A":[[1]],"b":[null]})),
        "b[0]",
        "null",
    );
    has(
        &msg("fit_predict", &json!({"points":[[0]],"values":[1]})),
        "x",
        "missing",
    );
    has(
        &msg("cluster_hashes", &json!({"items":[null]})),
        "items[0]",
        "null",
    );
    has(&msg("signal_scores", &json!({"size":null})), "size", "null");
    has(
        &msg("signal_scores", &json!({"size":1,"mime":null})),
        "mime",
        "null",
    );
    has(
        &msg("kernel", &json!({"xs":[[0]],"hs":[0],"epsilon_e":null})),
        "epsilon_e",
        "null",
    );
}
#[test]
fn non_object_and_core_h_width() {
    non_object("phash");
    // kernel hs width is checked against bits, but fit_predict h was
    // any u128 although phash is 64-bit: hamming counted phantom bits.
    assert!(handle_op(
        "fit_predict",
        &json!({"points":[[0],[2]],"values":[1,3],"x":[0],
            "h":"18446744073709551616"})
    )
    .is_err());
    let v = handle_op(
        "fit_predict",
        &json!({"points":[[0],[2]],"values":[1,3],"x":[0],
            "h":"18446744073709551615"}),
    )
    .unwrap();
    assert!(v["prediction"].as_f64().is_some_and(|p| p.is_finite()));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "size in [0, 1000000000000000] or data capped 1000000 chars",
        "mime canonical identity <=4096 no invisible/control",
        "values capped 64 finite numbers integers within 2^53",
        "a b non-negative integers or canonical integer strings",
        "xs hs non-empty equal length capped 512",
        "bits in [1, 128] default 64; hs narrower than bits",
        "A square matching b capped 512",
        "h 64-bit phash integer",
        "items capped 100000; string items capped 1000000 chars first 64 bytes hashed",
        "max_distance in [0, 128] default 4",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "phash",
        r#"{"op":"phash","input":{"values":[0],"values":[1]}}"#,
    );
}
