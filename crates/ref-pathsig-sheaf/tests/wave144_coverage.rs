//! Wave144 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_pathsig_sheaf::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-pathsig-sheaf"))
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
    let o = handle_op("energy", &json!({"xi":[0],"M":[[0]]})).unwrap();
    assert_eq!(o["energy"], json!(0.0));
    assert_eq!(o["softmax"], json!([1.0]));
    let o = handle_op("signature", &json!({"path":[[0,0],[1,2]]})).unwrap();
    assert_eq!(o["level1"], json!([1.0, 2.0]));
    let o = handle_op(
        "validate_restriction",
        &json!({"node_dims":[1,1],"edge":[0,1],"src_map":[[1]],"dst_map":[[1]]}),
    )
    .unwrap();
    assert_eq!(o["valid"], json!(true));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("energy", &json!({"xi":[0],"M":[[0]],"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    let m = msg(
        "energy",
        &json!({"xi":[0],"M":[[0]],"bogus\u{3164}\u{2800}":1}),
    );
    assert!(!m.contains('\u{3164}') && !m.contains('\u{2800}'), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("energy", &json!({"M":[[0]]})), "xi", "missing");
    has(&msg("energy", &json!({"xi":null,"M":[[0]]})), "xi", "null");
    has(
        &msg("energy", &json!({"xi":[null],"M":[[0]]})),
        "xi[0]",
        "null",
    );
    has(
        &msg("energy", &json!({"xi":[0],"M":[null]})),
        "M[0]",
        "null",
    );
    has(
        &msg("energy", &json!({"xi":[0],"M":[[null]]})),
        "M[0][0]",
        "null",
    );
    has(
        &msg("energy", &json!({"xi":[0],"M":[[0]],"beta":null})),
        "beta",
        "null",
    );
    has(
        &msg("energy", &json!({"xi":[0],"M":[[0]],"beta":"1"})),
        "beta",
        "string",
    );
    has(
        &msg("signature", &json!({"path":[[null]]})),
        "path[0][0]",
        "null",
    );
    has(
        &msg(
            "hybrid_update",
            &json!({"section":["x"],"M":[[0]],"path":[[0]]}),
        ),
        "section[0]",
        "string",
    );
    has(
        &msg(
            "validate_restriction",
            &json!({"node_dims":[null],"edge":[0,0],"src_map":[],"dst_map":[]}),
        ),
        "node_dims[0]",
        "null",
    );
    has(
        &msg(
            "validate_restriction",
            &json!({"node_dims":[1],"edge":[null,0],"src_map":[[1]],"dst_map":[[1]]}),
        ),
        "edge[0]",
        "null",
    );
    has(
        &msg(
            "update_restriction",
            &json!({"dst_map":[],"section":[],"path":[]}),
        ),
        "src_map",
        "missing",
    );
}
#[test]
fn non_object_and_core_scaled_energy_and_level1() {
    shape_named("energy");
    // 0.5*||xi||^2 overflowed via x*x although the energy is ~1e308.
    let o = handle_op("energy", &json!({"xi":[1e154,1e154],"M":[[0,0]]})).unwrap();
    let e = o["energy"].as_f64().unwrap();
    assert!(e.is_finite() && (e / 1e308 - 1.0).abs() < 1e-12, "{e}");
    // Level1 accumulated increments: [0,1e16,1,0] gave -1, true 0
    // (telescoping last-first, as signature_level1 already computed).
    let o = handle_op("signature", &json!({"path":[[0],[1e16],[1],[0]]})).unwrap();
    assert_eq!(o["level1"], json!([0.0]));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "beta > 0 exclusive",
        "rectangular M/path",
        "M rows match xi length",
        "section length must equal 2 * path dimension",
        "10000000 signature work",
        "integers within 2^53",
        "edge endpoints in range",
        "src_map/dst_map same row dimension",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("energy", "{\"xi\":[0],\"M\":[[0]]}");
    let (ok, _o, err) = run_bin(br#"{"op":"energy","input":{"xi":[0],"xi":[1],"M":[[0]]}}"#);
    assert!(!ok && err.contains("duplicate"), "{err}");
}
