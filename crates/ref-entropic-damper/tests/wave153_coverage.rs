//! Wave153 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_entropic_damper::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-entropic-damper"))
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
    json!({"t":0})
}
fn update(prior: f64, raw: f64) -> serde_json::Value {
    json!({"hypothesis":{"id":"h1","prior":prior},
        "evidence":{"id":"e1","classification":"X","text":""},
        "raw_likelihood":raw,"t":0,"class_weights":{"X":0.0}})
}
#[test]
fn valid_semantics_preserved_wave153() {
    assert_eq!(
        handle_op("pruning", &valid()).unwrap()["probability"],
        json!(0.9)
    );
    assert_eq!(
        handle_op("update", &update(0.5, 3.0)).unwrap()["posterior"],
        json!(0.75)
    );
    let v = handle_op("weights", &json!({"classifications":["X","X","Y"]})).unwrap();
    assert!((v["weights"]["X"].as_f64().unwrap() - 2.0 / 3.0).abs() < 1e-12);
    let v = handle_op("features", &json!({"text":"evidence plan"})).unwrap();
    assert_eq!(v["features"]["EVIDENCE"], json!(1));
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("pruning", valid());
    let mut u = update(0.5, 3.0);
    u["hypothesis"]["id"] = json!("h\u{e0100}");
    has(&msg("update", &u), "id", "invisible");
    let mut u = update(0.5, 3.0);
    u["evidence"]["classification"] = json!("X\u{3164}");
    has(&msg("update", &u), "classification", "invisible");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("features", &json!({})), "text", "missing");
    has(&msg("features", &json!({"text":null})), "text", "null");
    has(&msg("features", &json!({"text":7})), "text", "number");
    has(&msg("pruning", &json!({})), "t", "missing");
    has(&msg("pruning", &json!({"t":null})), "t", "null");
    has(&msg("weights", &json!({})), "classifications", "missing");
    has(
        &msg("weights", &json!({"classifications":null})),
        "classifications",
        "null",
    );
    has(
        &msg("weights", &json!({"classifications":[null]})),
        "classifications[0]",
        "null",
    );
    let mut u = update(0.5, 3.0);
    u.as_object_mut().unwrap().remove("hypothesis");
    has(&msg("update", &u), "hypothesis", "missing");
    let mut u = update(0.5, 3.0);
    u["hypothesis"] = json!(null);
    has(&msg("update", &u), "hypothesis", "null");
    let mut u = update(0.5, 3.0);
    u["hypothesis"].as_object_mut().unwrap().remove("prior");
    has(&msg("update", &u), "prior", "missing");
    let mut u = update(0.5, 3.0);
    u["hypothesis"]["prior"] = json!(null);
    has(&msg("update", &u), "prior", "null");
    let mut u = update(0.5, 3.0);
    u["evidence"].as_object_mut().unwrap().remove("text");
    has(&msg("update", &u), "text", "missing");
    let mut u = update(0.5, 3.0);
    u["evidence"]["text"] = json!(null);
    has(&msg("update", &u), "text", "null");
    let mut u = update(0.5, 3.0);
    u.as_object_mut().unwrap().remove("class_weights");
    has(&msg("update", &u), "class_weights", "missing");
    let mut u = update(0.5, 3.0);
    u["class_weights"] = json!(null);
    has(&msg("update", &u), "class_weights", "null");
    let mut u = update(0.5, 3.0);
    u.as_object_mut().unwrap().remove("raw_likelihood");
    has(&msg("update", &u), "raw_likelihood", "missing");
    has(
        &msg(
            "sequence",
            &json!({"hypothesis_id":"h1","raw_likelihoods":[3]}),
        ),
        "evidences",
        "missing",
    );
    has(
        &msg(
            "sequence",
            &json!({"hypothesis_id":"h1","evidences":null,"raw_likelihoods":[]}),
        ),
        "evidences",
        "null",
    );
    has(
        &msg(
            "sequence",
            &json!({"evidences":[
        {"id":"e1","classification":"X","text":"","timestamp":1}],"raw_likelihoods":[3]}),
        ),
        "hypothesis_id",
        "missing",
    );
    has(
        &msg(
            "sequence",
            &json!({"hypothesis_id":"h1","evidences":[null],"raw_likelihoods":[3]}),
        ),
        "evidences[0]",
        "null",
    );
    has(
        &msg(
            "sequence",
            &json!({"hypothesis_id":"h1","evidences":[
        {"id":"e1","classification":"X","text":""}],"raw_likelihoods":[3]}),
        ),
        "timestamp",
        "missing",
    );
}
#[test]
fn non_object_and_core_negative_entropy() {
    non_object("pruning");
    // (p + 1e-12) fudge: single-family entropy was -1e-12, not 0.
    let v = handle_op("features", &json!({"text":"evidence"})).unwrap();
    assert_eq!(v["shannon_entropy"], json!(0.0));
    assert_eq!(v["normalised_entropy"], json!(0.0));
    let v = handle_op("features", &json!({"text":"evidence plan"})).unwrap();
    assert!((v["shannon_entropy"].as_f64().unwrap() - 2.0f64.ln()).abs() < 1e-12);
    assert_eq!(
        handle_op("update", &update(0.0, 3.0)).unwrap()["posterior"],
        json!(0.0)
    );
    assert_eq!(
        handle_op("update", &update(1.0, 3.0)).unwrap()["posterior"],
        json!(1.0)
    );
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "text <=1000000 chars",
        "lam in [0,1]",
        "alpha finite >= 0",
        "evidence_ids unique non-blank",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check("pruning", r#"{"op":"pruning","input":{"t":0,"t":0}}"#);
}
