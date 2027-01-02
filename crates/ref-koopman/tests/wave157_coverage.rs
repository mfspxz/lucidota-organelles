//! Wave157 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_koopman::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-koopman"))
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

#[test]
fn valid_semantics_preserved_wave157() {
    assert_eq!(
        handle_op("lift", &json!({"x":[1.0,2.0]})).unwrap()["lifted"],
        json!([1.0, 2.0, 1.0, 4.0, 2.0])
    );
    let out = handle_op("lift", &json!({"x":[3.0],"degree":3})).unwrap();
    assert!(out["warning"].as_str().unwrap().contains("degree 3"));
    assert_eq!(
        handle_op(
            "forecast",
            &json!({"K":[[0.0,1.0],[1.0,0.0]],"x0":[1.0,2.0],"steps":2})
        )
        .unwrap()["forecast"],
        json!([[2.0, 1.0], [1.0, 2.0]])
    );
    assert!(handle_op(
        "fit",
        &json!({"trajectory":[[1.0],[2.0],[4.0],[8.0]],"rank":1})
    )
    .is_ok());
}

#[test]
fn extended_invisibles_echo_and_rejection() {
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
    let mut v = json!({"x":[1.0]});
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg("lift", &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}

#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("lift", &json!({})), "x", "missing");
    has(&msg("lift", &json!({"x":null})), "x", "null");
    has(&msg("lift", &json!({"x":"1"})), "x", "string");
    has(
        &msg("lift", &json!({"x":[1.0],"degree":null})),
        "degree",
        "null",
    );
    has(
        &msg("lift", &json!({"x":[1.0],"degree":"2"})),
        "degree",
        "string",
    );
    has(
        &msg("dmd", &json!({"X":[[1.0]],"X_prime":[[2.0]],"rank":null})),
        "rank",
        "null",
    );
    has(
        &msg("forecast", &json!({"K":[[1.0]],"x0":[1.0]})),
        "steps",
        "missing",
    );
    has(
        &msg("forecast", &json!({"K":[[1.0]],"x0":[1.0],"steps":null})),
        "steps",
        "null",
    );
    has(
        &msg("forecast", &json!({"K":[[1.0]],"x0":[1.0],"steps":"2"})),
        "steps",
        "string",
    );
}

#[test]
fn non_object_and_core_element_shape() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("lift", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
    // Core defect: mistyped elements were masked behind a generic
    // "finite numbers required" — index and actual shape unnamed.
    has(&msg("lift", &json!({"x":[1.0,"2"]})), "x[1]", "string");
    has(
        &msg("dmd", &json!({"X":[[1.0,null]],"X_prime":[[2.0,2.0]]})),
        "X[0][1]",
        "null",
    );
    has(
        &msg("forecast", &json!({"K":[[true]],"x0":[1.0],"steps":1})),
        "K[0][0]",
        "boolean",
    );
    // Oversized matrix shape is refused from the declared shape,
    // before materializing every row.
    let big = json!({"X": vec![vec![1.0; 2000]; 100], "X_prime": vec![vec![1.0; 2000]; 100]});
    has(&msg("dmd", &big), "X", "caps");
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "element"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
    let from_file: serde_json::Value =
        serde_json::from_str(include_str!("../manifests/koopman.v1.json")).unwrap();
    assert_eq!(
        from_file["contracts"][0]["mutation_class"],
        json!("read_only"),
        "{from_file}"
    );
    assert!(
        from_file["description"]
            .as_str()
            .unwrap()
            .contains("invisible"),
        "{from_file}"
    );
}

#[test]
fn cli_duplicate_keys_rejected() {
    let p = ["{\"op\":\"lift\",\"\\u006fp\":\"lift\",\"input\":{}}"].concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(br#"{"op":"lift","input":{"x":[1],"x":[2]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
