use ref_decision_hygiene::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-decision-hygiene"))
        .args(args)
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
fn binary_bundle(valid_env: &[u8], op: &str) {
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid_env);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let missing = ["{\"op\":\"", op, "\"}"].concat();
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(
        !run_bin(&["--bogus"], valid_env).0,
        "unknown CLI arg ignored"
    );
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid_env).0, "valid envelope refused");
}
fn manifest_file_current(file: &str) {
    let path = format!("{}/manifests/{file}", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}
fn schema(c: usize, prop: &str) -> serde_json::Value {
    manifest().contracts[c].input_schema["properties"][prop].clone()
}

#[test]
fn valid_semantics_preserved_wave115() {
    let v = handle_op("score", &json!({"counts":{"evidence_count":2}})).unwrap();
    assert_eq!(v["score"], json!(3200));
    let v = handle_op("excerpt", &json!({"text":"  a  b ","n":3})).unwrap();
    assert_eq!(v["excerpt"], json!("a b"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave115() {
    manifest_file_current("decision-hygiene.v1.json");
    assert_eq!(schema(0, "text")["maxLength"], json!(1000000));
    assert_eq!(schema(1, "counts")["additionalProperties"], json!(false));
    assert_eq!(
        schema(1, "counts")["properties"]["evidence_count"]["maximum"],
        json!(1000000000)
    );
    assert_eq!(
        schema(1, "counts")["properties"]["risk_count"]["minimum"],
        json!(0)
    );
    assert_eq!(schema(2, "text")["maxLength"], json!(1000000));
    assert_eq!(schema(2, "n")["minimum"], json!(0));
    assert_eq!(schema(2, "n")["maximum"], json!(100000));
    assert_eq!(schema(2, "n")["default"], json!(260));
    for c in [3, 4] {
        assert_eq!(schema(c, "rows")["items"]["type"], json!("object"));
    }
}
#[test]
fn binary_surface_bounded_wave115() {
    binary_bundle(br#"{"op":"score","input":{"counts":{}}}"#, "score");
}
#[test]
fn canonical_text_wave115() {
    for id in ["evi\u{202e}dence", "evi\u{200b}dence", "evi\u{feff}dence"] {
        assert!(handle_op("counts", &json!({"text":id})).is_err(), "{id:?}");
        assert!(handle_op("excerpt", &json!({"text":id})).is_err(), "{id:?}");
    }
}
#[test]
fn excerpt_grapheme_clusters_wave115() {
    // Char truncation split combining sequences and ZWJ emoji.
    let v = handle_op("excerpt", &json!({"text":"e\u{301}xyz","n":1})).unwrap();
    assert_eq!(v["excerpt"], json!("e\u{301}"));
    let v = handle_op(
        "excerpt",
        &json!({"text":"\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}ab","n":1}),
    )
    .unwrap();
    assert_eq!(
        v["excerpt"],
        json!("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}")
    );
}
#[test]
fn compare_halves_offset_chronology_wave115() {
    // Raw string sort ignored UTC offsets: 12:00+14:00 is 22:00Z the
    // previous day, before 01:00Z.
    let rows = json!([
        {"occurred_at":"2026-01-01T01:00:00Z","score":1000},
        {"occurred_at":"2026-01-01T12:00:00+14:00","score":0},
        {"occurred_at":"2025-12-31T23:00:00Z","score":0},
        {"occurred_at":"2026-01-02T00:00:00Z","score":1000},
        {"occurred_at":"2026-01-03T00:00:00Z","score":1000}]);
    let v = handle_op("compare_halves", &json!({"rows":rows})).unwrap();
    assert_eq!(v["early_avg_score"], json!(0.0), "{v}");
    assert_eq!(v["late_avg_score"], json!(1000.0), "{v}");
}
