//! Wave152 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_sheaf_cohomology::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-sheaf-cohomology"))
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

fn valid() -> serde_json::Value {
    json!({"node_dims":{"a":1,"b":1},"edges":[["a","b"]],
           "restrictions":[{"edge":["a","b"],"src_map":[[1.0]],"dst_map":[[1.0]]}],
           "sections":{"a":[1.0],"b":[2.0]}})
}
#[test]
fn valid_semantics_preserved_wave152() {
    assert_eq!(
        handle_op("residual", &valid()).unwrap()["residual"],
        json!([1.0])
    );
    let v = handle_op("identity", &json!({"dim":1,"adj":{"a":["b"],"b":["a"]}})).unwrap();
    assert_eq!(v["delta"], json!([[-1.0, 1.0]]));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("residual", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        let mut v = valid();
        v["node_dims"] = json!({bad:1,"b":1});
        assert!(
            handle_op("coboundary", &v).is_err(),
            "{bad:?} node accepted"
        );
        assert!(
            handle_op("identity", &json!({"dim":1,"adj":{bad:[]}})).is_err(),
            "{bad:?} adj node accepted"
        );
    }
    let mut v = valid();
    v["sections"] = json!({"bogus\u{e0100}":[1.0]});
    let m = msg("residual", &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(
        &msg("coboundary", &json!({"edges":[],"restrictions":[]})),
        "node_dims",
        "missing",
    );
    let mut base = valid();
    base.as_object_mut().unwrap().remove("sections");
    let mut v = base.clone();
    v["node_dims"] = json!(null);
    has(&msg("coboundary", &v), "node_dims", "null");
    let mut v = base.clone();
    v["node_dims"]["a"] = json!(null);
    has(&msg("coboundary", &v), "node_dims.a", "null");
    let mut v = base.clone();
    v.as_object_mut().unwrap().remove("edges");
    has(&msg("coboundary", &v), "edges", "missing");
    let mut v = base.clone();
    v["edges"] = json!(null);
    has(&msg("coboundary", &v), "edges", "null");
    let mut v = base.clone();
    v["edges"] = json!([null]);
    has(&msg("coboundary", &v), "edges[0]", "null");
    let mut v = base.clone();
    v["edges"] = json!([[null, "b"]]);
    has(&msg("coboundary", &v), "edges[0][0]", "null");
    let mut v = base.clone();
    v.as_object_mut().unwrap().remove("restrictions");
    has(&msg("coboundary", &v), "restrictions", "missing");
    let mut v = base.clone();
    v["restrictions"] = json!([null]);
    has(&msg("coboundary", &v), "restrictions[0]", "null");
    let mut v = base.clone();
    v["restrictions"][0]
        .as_object_mut()
        .unwrap()
        .remove("src_map");
    has(&msg("coboundary", &v), "src_map", "missing");
    let mut v = base.clone();
    v["restrictions"][0]["dst_map"] = json!(null);
    has(&msg("coboundary", &v), "dst_map", "null");
    let mut v = base.clone();
    v["nodes"] = json!(null);
    has(&msg("coboundary", &v), "nodes", "null");
    let mut v = valid();
    v["sections"] = json!(null);
    has(&msg("residual", &v), "sections", "null");
    let mut v = valid();
    v["sections"]["a"] = json!(null);
    has(&msg("residual", &v), "sections.a", "null");
    let mut v = valid();
    v["tol"] = json!(null);
    has(&msg("inconsistency", &v), "tol", "null");
    has(&msg("identity", &json!({"adj":{}})), "dim", "missing");
    has(
        &msg("identity", &json!({"dim":null,"adj":{}})),
        "dim",
        "null",
    );
    has(&msg("identity", &json!({"dim":1})), "adj", "missing");
    has(
        &msg("identity", &json!({"dim":1,"adj":null})),
        "adj",
        "null",
    );
    has(
        &msg("identity", &json!({"dim":1,"adj":{"a":null}})),
        "adj.a",
        "null",
    );
}
#[test]
fn non_object_and_core_vacuous_restriction() {
    non_object("coboundary");
    // Zero-row restriction on positive-dim nodes silently reported
    // every section consistent (empty residual).
    let mut v = valid();
    v["restrictions"][0]["src_map"] = json!([]);
    v["restrictions"][0]["dst_map"] = json!([]);
    has(&msg("inconsistency", &v), "restriction", "empty");
    assert!(handle_op("inconsistency", &valid()).is_ok());
    let z = json!({"node_dims":{"a":0,"b":0},"edges":[["a","b"]],
        "restrictions":[{"edge":["a","b"],"src_map":[],"dst_map":[]}]});
    assert!(handle_op("coboundary", &z).is_ok());
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "node names non-blank unpadded <=4096 no invisible/control",
        "restriction maps non-empty for positive-dim nodes",
        "tol finite >= 0",
        "dim integer in [0, 1024]",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "identity",
        r#"{"op":"identity","input":{"dim":1,"dim":1,"adj":{}}}"#,
    );
}
