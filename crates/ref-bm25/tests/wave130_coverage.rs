//! Wave130 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_bm25::{handle_op, manifest, tokenize};
use serde_json::json;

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
fn docs() -> serde_json::Value {
    json!([{"id":"d1","text":"the quick fox"},{"id":"d2","text":"lazy dog"}])
}

#[test]
fn valid_rank_idf_preserved_wave130() {
    let o = handle_op("rank", &json!({"documents":docs(),"query":"quick fox"})).unwrap();
    assert_eq!(o["results"][0]["id"], "d1");
    assert!(o["results"][0]["score"].as_f64().unwrap() > 0.0);
    assert_eq!(tokenize("café42 x_y"), vec!["café42", "x", "y"]);
    let o = handle_op("idf", &json!({"doc_count":10,"doc_freq":2})).unwrap();
    assert!((o["idf"].as_f64().unwrap() - (1.0f64 + 8.5 / 2.5).ln()).abs() < 1e-15);
}

#[test]
fn extended_invisibles_masked_and_doc_ids_rejected() {
    let op = format!("x\u{e0100}\u{3164}{}", "y".repeat(100));
    let e = handle_op(&op, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}') && !e.message.contains('\u{3164}'),
        "invisible leaked: {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker: {}", e.message);
    for id in ["d\u{e0100}1", "d\u{3164}1", "d\u{00a0}1", "d\u{3000}1"] {
        let e = handle_op(
            "rank",
            &json!({"documents":[{"id":id,"text":"fox"}],"query":"fox"}),
        )
        .unwrap_err();
        assert!(e.message.contains("id"), "{id:?}: {}", e.message);
    }
}

#[test]
fn missing_null_mistyped_and_element_errors_distinct() {
    let missing = handle_op("rank", &json!({"query":"fox"})).unwrap_err();
    let null = handle_op("rank", &json!({"documents":null,"query":"fox"})).unwrap_err();
    let mistyped = handle_op("rank", &json!({"documents":"x","query":"fox"})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = handle_op(
        "rank",
        &json!({"documents":[{"id":"d1","text":"fox"},{"id":null,"text":"dog"}],"query":"fox"}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("[1]") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("rank", &json!({"documents":docs(),"query":"fox","k1":null})).unwrap_err();
    assert!(
        e.message.contains("k1") && e.message.contains("null"),
        "{}",
        e.message
    );
    let e = handle_op("idf", &json!({"doc_count":10})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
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
    let k1 = &m.contracts[0].input_schema["properties"]["k1"];
    assert!(
        k1["description"]
            .as_str()
            .unwrap_or("")
            .contains("(0,1000]"),
        "k1 exclusivity undeclared: {k1}"
    );
    let text =
        &m.contracts[0].input_schema["properties"]["documents"]["items"]["properties"]["text"];
    assert!(
        text["description"].as_str().unwrap_or("").contains("bytes"),
        "text byte bound undeclared: {text}"
    );
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/manifests/bm25.v1.json");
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
        &br#"{"op":"rank","op":"idf","input":{"doc_count":1,"doc_freq":0}}"#[..],
        &br#"{"op":"rank","input":{"documents":[],"documents":[],"query":"x"}}"#[..],
    ] {
        let (ok, _o, err) = run_bin(input);
        assert!(!ok && err.contains("duplicate"), "dup accepted: {err}");
    }
    let (ok, out, _e) = run_bin(br#"{"op":"idf","input":{"doc_count":10,"doc_freq":2}}"#);
    assert!(ok && out.contains("idf"), "{out}");
}

#[test]
fn tokenize_invisible_and_final_sigma_identity() {
    // Zero-width/format chars split one word into two tokens, so a
    // document containing "hel<ZWSP>lo" never matched query "hello";
    // Greek final sigma made case variants distinct tokens.
    assert_eq!(tokenize("hel\u{200b}lo"), vec!["hello"]);
    assert_eq!(tokenize("hel\u{e0100}lo"), vec!["hello"]);
    assert_eq!(tokenize("ΟΣ"), tokenize("οσ"));
    let o = handle_op(
        "rank",
        &json!({"documents":[{"id":"d1","text":"hel\u{200b}lo world"}],"query":"hello"}),
    )
    .unwrap();
    assert!(o["results"][0]["score"].as_f64().unwrap() > 0.0);
}
