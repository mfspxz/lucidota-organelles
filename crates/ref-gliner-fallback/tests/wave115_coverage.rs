use ref_gliner_fallback::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-gliner-fallback"))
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
    let v = handle_op(
        "literal",
        &json!({"text":"KORPUS korpus","labels":["KORPUS"]}),
    )
    .unwrap();
    assert_eq!(v["spans"].as_array().unwrap().len(), 2);
    let v = handle_op("parse_labels", &json!({"raw":" A, B "})).unwrap();
    assert_eq!(v["labels"], json!(["A", "B"]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave115() {
    manifest_file_current("gliner-fallback.v1.json");
    assert_eq!(schema(0, "labels")["items"]["type"], json!("string"));
    assert_eq!(schema(0, "labels")["items"]["maxLength"], json!(256));
    assert_eq!(schema(1, "labels")["items"]["maxLength"], json!(256));
    assert_eq!(schema(3, "text")["maxLength"], json!(1000000));
    assert_eq!(schema(3, "labels")["items"]["type"], json!("string"));
    assert_eq!(schema(3, "labels")["items"]["maxLength"], json!(256));
    assert_eq!(schema(3, "model")["type"], json!("null"));
    assert_eq!(schema(3, "generated_at")["maxLength"], json!(4096));
}
#[test]
fn binary_surface_bounded_wave115() {
    binary_bundle(br#"{"op":"parse_labels","input":{}}"#, "parse_labels");
}
#[test]
fn canonical_identity_wave115() {
    for id in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        assert!(
            handle_op("literal", &json!({"text":"x","labels":[id]})).is_err(),
            "{id:?}"
        );
        assert!(
            handle_op("extract", &json!({"text":"x","availability":id})).is_err(),
            "{id:?}"
        );
        assert!(
            handle_op("extract", &json!({"text":"x","generated_at":id})).is_err(),
            "{id:?}"
        );
    }
}
#[test]
fn parse_labels_no_silent_truncation_wave115() {
    let raw = (0..65)
        .map(|i| format!("L{i}"))
        .collect::<Vec<_>>()
        .join(",");
    assert!(handle_op("parse_labels", &json!({"raw":raw})).is_err());
    let raw = (0..64)
        .map(|i| format!("L{i}"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        handle_op("parse_labels", &json!({"raw":raw})).unwrap()["labels"]
            .as_array()
            .unwrap()
            .len(),
        64
    );
}
#[test]
fn code_span_text_matches_offsets_wave115() {
    let text = "from foo import bar\nclass FooError(Exception): pass\n";
    let v = handle_op("code_fallback", &json!({"text":text})).unwrap();
    let chars: Vec<char> = text.chars().collect();
    for s in v["spans"].as_array().unwrap() {
        let (a, b) = (
            s["start"].as_u64().unwrap() as usize,
            s["end"].as_u64().unwrap() as usize,
        );
        let slice: String = chars[a..b].iter().collect();
        assert_eq!(
            s["text"].as_str().unwrap(),
            slice,
            "span text/offset mismatch: {s}"
        );
    }
    assert!(v["spans"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["label"] == "IMPORT_STATEMENT"));
}
