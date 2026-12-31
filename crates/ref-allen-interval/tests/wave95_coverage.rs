//! Wave95 coverage: valid semantics preserved + defect fixes (HOLD Jan1).

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-allen-interval"))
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

use ref_allen_interval::{compose, handle_op, manifest, relate, RELATIONS};
use serde_json::json;

#[test]
fn valid_relate_compose_preserved_wave95() {
    assert_eq!(relate((0.0, 3.0), (2.0, 5.0)).unwrap(), "overlaps");
    assert_eq!(compose("meets", "overlaps").unwrap(), vec!["before"]);
    let o = handle_op("relate", &json!({"a":[0,1],"b":[1,2]})).unwrap();
    assert_eq!(o["relation"], "meets");
    assert_eq!(o["inverse"], "met_by");
}

#[test]
fn error_echoes_bounded_and_masked_wave95() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo"
    );
    let e = handle_op("relate", &json!({"a":[0,1],"b":[2,3], big.clone():1})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo"
    );
    // unknown relation echoed control/bidi verbatim
    let e = compose("before\u{202e}\u{200b}", "before").unwrap_err();
    assert!(
        !e.message.contains('\u{202e}') && !e.message.contains('\u{200b}'),
        "{}",
        e.message
    );
}

#[test]
fn manifest_file_current_wave95() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/allen-interval.v1.json"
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
fn schema_declares_relation_enum_and_endpoint_type() {
    let m = manifest();
    let first = &m.contracts[1].input_schema["properties"]["first"];
    let en: Vec<&str> = first["enum"]
        .as_array()
        .unwrap_or_else(|| panic!("first has no enum: {first}"))
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(en, RELATIONS.to_vec());
    assert_eq!(first["maxLength"], json!(64));
    let a = &m.contracts[0].input_schema["properties"]["a"];
    assert_eq!(
        a["items"]["type"],
        json!("number"),
        "endpoints untyped: {a}"
    );
}

#[test]
fn stdin_bounded_wave95() {
    let mut input = vec![b' '; 17 * 1024 * 1024];
    input.extend_from_slice(br#"{"op":"relate","input":{"a":[0,1],"b":[2,3]}}"#);
    let (ok, _o, err) = run_bin(&input);
    assert!(!ok && err.contains("stdin"), "unbounded stdin: {err}");
}

#[test]
fn envelope_strict_wave95() {
    let (ok, _o, _e) = run_bin(br#"{"op":"relate","input":{"a":[0,1],"b":[2,3]},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, _o, err) = run_bin(br#"{"op":"relate"}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, out, _e) = run_bin(br#"{"op":"relate","input":{"a":[0,1],"b":[2,3]}}"#);
    assert!(ok && out.contains("before"), "{out}");
}
