//! Wave95 coverage: valid semantics preserved + defect fixes (HOLD Jan1).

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
fn envelope_and_stdin_strict(valid: &[u8], marker: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
    let mut extra = valid.to_vec();
    extra.insert(extra.len() - 1, b',');
    // rebuild a known-bad envelope instead of splicing JSON text
    let _ = extra;
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(br#"{"op":"x"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let (ok, out, _e) = run_bin(valid);
    assert!(ok && out.contains(marker), "{out}");
}

use ref_fellegi_sunter::{classify, handle_op, manifest, score, weight};
use serde_json::json;

#[test]
fn valid_score_classify_preserved_wave95() {
    let fields = json!([{"name":"surname","m":0.9,"u":0.01,"agree":true}]);
    let o = score(&json!({"prior_match_prob":0.5,"fields":fields})).unwrap();
    assert!((o["likelihood_ratio"].as_f64().unwrap() - 90.0).abs() < 1e-9);
    let c = classify(&json!({"upper":6.0,"lower":0.0,"pairs":[
        {"id":"p1","fields":json!([{"name":"surname","m":0.9,"u":0.01,"agree":true}])}]}))
    .unwrap();
    assert_eq!(c["pairs"][0]["class"], "match");
}

#[test]
fn invisible_field_names_and_pair_ids_rejected() {
    for name in ["a\u{200b}", "\u{feff}a", "a\u{202e}b", "a\u{2060}"] {
        assert!(
            weight(&json!([{"name":name,"m":0.9,"u":0.1,"agree":true}])).is_err(),
            "invisible field name accepted: {name:?}"
        );
        assert!(
            classify(&json!({"upper":1.0,"lower":0.0,"pairs":[
                {"id":name,"fields":[{"name":"f","m":0.9,"u":0.1,"agree":true}]}]}))
            .is_err(),
            "invisible pair id accepted: {name:?}"
        );
    }
}

#[test]
fn extreme_weight_finite_in_log_domain() {
    // m/u overflows f64 (u subnormal) but log2 weight is ~1074, finite;
    // classify must be able to use it.
    let (w, _) = weight(&json!([
        {"name":"f","m":0.9999999999999999,"u":5e-324,"agree":true}]))
    .unwrap();
    assert!(w.is_finite() && w > 1000.0, "weight {w}");
    let c = classify(&json!({"upper":2000.0,"lower":0.0,"pairs":[
        {"id":"p","fields":[{"name":"f","m":0.9999999999999999,"u":5e-324,"agree":true}]}]}))
    .unwrap();
    assert_eq!(c["pairs"][0]["class"], "possible");
    // disagreement ratio underflows to 0 the same way
    let (w2, _) = weight(&json!([
        {"name":"f","m":0.9999999999999999,"u":5e-324,"agree":false}]))
    .unwrap();
    assert!(w2.is_finite() && w2 < -40.0, "weight {w2}");
}

#[test]
fn error_echoes_bounded_and_masked_wave95() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let e = handle_op(
        "score",
        &json!({"prior_match_prob":0.5,"fields":[],"x":1, big.clone():1}),
    )
    .unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
}

#[test]
fn manifest_file_and_nested_schema_current() {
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
    let m = manifest();
    let f = &m.contracts[0].input_schema["properties"]["fields"]["items"];
    assert_eq!(
        f["additionalProperties"],
        json!(false),
        "field items open: {f}"
    );
    assert_eq!(f["properties"]["name"]["maxLength"], json!(256));
    let p = &m.contracts[1].input_schema["properties"]["pairs"]["items"];
    assert_eq!(
        p["additionalProperties"],
        json!(false),
        "pair items open: {p}"
    );
    assert_eq!(
        m.contracts[0].input_schema["properties"]["prior_match_prob"]["maximum"],
        json!(1)
    );
}

#[test]
fn stdin_and_envelope_strict_wave95() {
    let (ok, _o, _e) = run_bin(
        br#"{"op":"score","input":{"prior_match_prob":0.5,"fields":[{"name":"f","m":0.9,"u":0.1,"agree":true}]},"evil":1}"#,
    );
    assert!(!ok, "extra envelope field accepted");
    envelope_and_stdin_strict(
        br#"{"op":"score","input":{"prior_match_prob":0.5,"fields":[{"name":"f","m":0.9,"u":0.1,"agree":true}]}}"#,
        "total_weight",
    );
}
