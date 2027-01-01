//! Wave130 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_fellegi_sunter::{classify, handle_op, manifest, score};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-fellegi-sunter"))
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
fn field(name: &str, m: f64, u: f64, agree: bool) -> serde_json::Value {
    json!({"name":name,"m":m,"u":u,"agree":agree})
}

#[test]
fn valid_score_classify_preserved_wave130() {
    let o = score(&json!({"prior_match_prob":0.25,"fields":[
        field("a",0.9,0.1,true), field("b",0.8,0.2,false)]}))
    .unwrap();
    // log2(9) + log2(0.2/0.8) = log2(9)-2
    assert!((o["total_weight"].as_f64().unwrap() - (9f64.log2() - 2.0)).abs() < 1e-12);
    let c = classify(&json!({"upper":2.0,"lower":-2.0,"pairs":[
        {"id":"p1","fields":[field("a",0.9,0.1,true)]},
        {"id":"p2","fields":[field("a",0.9,0.1,false)]}]}))
    .unwrap();
    assert_eq!(c["counts"], json!({"match":1,"possible":0,"non_match":1}));
}

#[test]
fn extended_invisibles_and_non_ascii_space_identities_rejected() {
    let op = format!("x\u{e0100}\u{3164}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{3164}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    for name in [
        "a\u{e0100}",
        "a\u{3164}b",
        "a\u{00a0}b",
        "a\u{3000}b",
        "a\u{e0001}b",
    ] {
        let e = score(&json!({"prior_match_prob":0.5,"fields":[field(name,0.9,0.1,true)]}))
            .unwrap_err();
        assert!(e.message.contains("name"), "{name:?}: {}", e.message);
    }
    // Plain internal space remains a valid distinct name.
    assert!(score(&json!({"prior_match_prob":0.5,"fields":[field("a b",0.9,0.1,true)]})).is_ok());
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let missing = score(&json!({"fields":[field("a",0.9,0.1,true)]})).unwrap_err();
    let null =
        score(&json!({"prior_match_prob":null,"fields":[field("a",0.9,0.1,true)]})).unwrap_err();
    let mistyped =
        score(&json!({"prior_match_prob":"x","fields":[field("a",0.9,0.1,true)]})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = score(&json!({"prior_match_prob":0.5,"fields":[
        field("a",0.9,0.1,true), {"name":"b","m":null,"u":0.1,"agree":true}]}))
    .unwrap_err();
    assert!(
        e.message.contains("[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = classify(&json!({"upper":1.0,"pairs":[]})).unwrap_err();
    assert!(
        e.message.contains("lower") && e.message.contains("missing"),
        "{}",
        e.message
    );
}

#[test]
fn manifest_mutation_class_and_schema_current() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(
            format!("{:?}", c.mutation_class),
            "Some(ReadOnly)",
            "{}",
            c.op
        );
    }
    let prior = &m.contracts[0].input_schema["properties"]["prior_match_prob"];
    assert!(
        prior["description"]
            .as_str()
            .unwrap_or("")
            .contains("(0,1)"),
        "exclusivity undeclared: {prior}"
    );
    let f = &m.contracts[0].input_schema["properties"]["fields"];
    assert!(
        f["description"].as_str().unwrap_or("").contains("unique"),
        "name uniqueness undeclared: {f}"
    );
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/fellegi-sunter.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}

#[test]
fn cli_duplicate_json_keys_rejected() {
    for input in [
        &br#"{"op":"score","op":"classify","input":{}}"#[..],
        &br#"{"op":"score","input":{"prior_match_prob":0.5,"prior_match_prob":0.9,"fields":[]}}"#[..],
        &br#"{"op":"score","input":{"prior_match_prob":0.5,"fields":[{"name":"a","name":"b","m":0.9,"u":0.1,"agree":true}]}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(
        br#"{"op":"score","input":{"prior_match_prob":0.5,"fields":[{"name":"a","m":0.9,"u":0.1,"agree":true}]}}"#,
    );
    assert!(ok && out.contains("total_weight"), "{out}");
}

#[test]
fn total_weight_permutation_invariant() {
    // Summation in input order made the same field set total differ in
    // the last ulps under permutation; names are unique, so sum in
    // canonical name order.
    let mut fields: Vec<serde_json::Value> = (0..512)
        .map(|i| {
            let m = 0.5 + (i as f64) * 0.0009;
            field(&format!("f{i:03}"), m, 0.123_456_789, i % 3 != 0)
        })
        .collect();
    let a = score(&json!({"prior_match_prob":0.5,"fields":fields.clone()})).unwrap();
    fields.reverse();
    let b = score(&json!({"prior_match_prob":0.5,"fields":fields})).unwrap();
    assert_eq!(a["total_weight"], b["total_weight"]);
    assert_eq!(a["posterior_match_prob"], b["posterior_match_prob"]);
}
