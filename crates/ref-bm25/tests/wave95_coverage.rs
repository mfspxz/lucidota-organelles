//! Wave95 coverage: valid semantics preserved + defect fixes (HOLD Jan1).

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bm25"))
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

use ref_bm25::{handle_op, manifest, rank};
use serde_json::json;

#[test]
fn valid_rank_idf_preserved_wave95() {
    let docs = vec![
        ("d1".to_string(), "alpha beta".to_string()),
        ("d2".to_string(), "beta gamma".to_string()),
    ];
    let o = rank(&docs, "alpha", 1.2, 0.75, 10).unwrap();
    assert_eq!(o["results"][0]["id"], "d1");
    assert!(o["results"][0]["score"].as_f64().unwrap() > 0.0);
    let i = handle_op("idf", &json!({"doc_count":10,"doc_freq":1})).unwrap();
    assert!(i["idf"].as_f64().unwrap() > 1.0);
}

#[test]
fn invisible_doc_ids_rejected() {
    for id in ["d\u{200b}1", "\u{feff}d1", "d\u{202e}1", "d\u{2060}1"] {
        let docs = vec![(id.to_string(), "alpha".to_string())];
        assert!(
            rank(&docs, "alpha", 1.2, 0.75, 10).is_err(),
            "invisible id {id:?}"
        );
    }
}

#[test]
fn total_corpus_text_budget_enforced() {
    // per-doc cap is 100KB and doc cap 5000: 200 docs x 100KB = 20MB of
    // tokenization with no total budget (500MB at the caps).
    let text = "alpha ".repeat(16_666); // 99,996 bytes
    let docs: Vec<(String, String)> = (0..200).map(|i| (format!("d{i}"), text.clone())).collect();
    let e = rank(&docs, "alpha", 1.2, 0.75, 1).unwrap_err();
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
    let e = handle_op("idf", &json!({"doc_count":1,"doc_freq":0, big.clone():1})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/bm25.v1.json");
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    let m = manifest();
    let rank_schema = &m.contracts[0].input_schema;
    assert_eq!(
        rank_schema["properties"]["query"]["maxLength"],
        json!(100000),
        "query unbounded in schema"
    );
    let doc = &rank_schema["properties"]["documents"]["items"];
    assert_eq!(
        doc["additionalProperties"],
        json!(false),
        "doc items open: {doc}"
    );
    assert_eq!(doc["properties"]["id"]["maxLength"], json!(256));
    assert_eq!(
        m.contracts[1].input_schema["properties"]["doc_count"]["minimum"],
        json!(1)
    );
}

#[test]
fn stdin_and_envelope_strict_wave95() {
    let (ok, _o, _e) = run_bin(br#"{"op":"idf","input":{"doc_count":10,"doc_freq":1},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    envelope_and_stdin_strict(
        br#"{"op":"idf","input":{"doc_count":10,"doc_freq":1}}"#,
        "idf",
    );
}
