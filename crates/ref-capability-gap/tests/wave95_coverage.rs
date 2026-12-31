//! Wave95 coverage: valid semantics preserved + defect fixes (HOLD Jan1).

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-capability-gap"))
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

use ref_capability_gap::{handle_op, manifest, normalize_id};
use serde_json::json;

#[test]
fn valid_gap_frequency_preserved_wave95() {
    let o = handle_op(
        "gap",
        &json!({"required":["Alpha One","beta"],"available":["alpha-one"]}),
    )
    .unwrap();
    assert_eq!(o["missing"], json!(["beta"]));
    assert_eq!(o["coverage"], 0.5);
    let f = handle_op("frequency", &json!({"items":["b","A","b"]})).unwrap();
    assert_eq!(f["counts"][0], json!({"id":"b","count":2}));
}

#[test]
fn normalization_identity_holes_closed() {
    // format/invisible chars outside the wave62 set minted distinct ids
    for raw in [
        "a\u{fe0f}",
        "a\u{e0041}",
        "a\u{061c}b",
        "a\u{034f}",
        "a\u{2800}b",
        "a\u{180e}b",
    ] {
        assert!(normalize_id(raw).is_err(), "invisible accepted: {raw:?}");
    }
    // Greek final sigma: case variants of the same word must coincide
    assert_eq!(normalize_id("ΟΣ").unwrap(), normalize_id("ος").unwrap());
    assert_eq!(normalize_id("ΟΣ").unwrap(), "οσ");
}

#[test]
fn total_id_text_budget_enforced() {
    // 1000 ids x ~16KB of separators each: per-id caps pass, the list
    // as a whole is ~16MB of scan/clone work with no total budget.
    let raw = format!("a{}", "-".repeat(16_000));
    let items: Vec<String> = (0..1000).map(|_| raw.clone()).collect();
    let e = handle_op("frequency", &json!({"items": items})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}

#[test]
fn error_echoes_bounded_and_masked_wave95() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let e = handle_op("gap", &json!({"required":[],"available":[], big.clone():1})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
    // empty-normalizing id echoed the whole raw string (up to 16KB)
    let seps = "-".repeat(16_000);
    let e = normalize_id(&seps).unwrap_err();
    assert!(e.message.len() <= 200, "raw echo {} chars", e.message.len());
}

#[test]
fn manifest_file_and_item_schema_current() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/capability-gap.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let items = &m.contracts[0].input_schema["properties"]["required"]["items"];
    assert_eq!(items["type"], json!("string"), "id items untyped: {items}");
    assert!(
        items["maxLength"].as_u64().is_some(),
        "id items unbounded: {items}"
    );
}

#[test]
fn stdin_and_envelope_strict_wave95() {
    let (ok, _o, _e) = run_bin(br#"{"op":"gap","input":{"required":[],"available":[]},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    envelope_and_stdin_strict(
        br#"{"op":"gap","input":{"required":["a"],"available":[]}}"#,
        "missing",
    );
}
