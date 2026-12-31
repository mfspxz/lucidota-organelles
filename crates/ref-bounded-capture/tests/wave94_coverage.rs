//! Wave94 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_bounded_capture::{capture, handle_op, manifest, verify};
use serde_json::json;

fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-bounded-capture"))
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

#[test]
fn valid_capture_and_verify_preserved() {
    let o = capture("hello world", 32).unwrap();
    assert_eq!(o["captured"], "hello world");
    assert_eq!(o["truncated"], false);
    let text = "a".repeat(500) + &"z".repeat(500);
    let o = capture(&text, 64).unwrap();
    assert_eq!(o["captured_chars"], 64);
    assert_eq!(
        o["omitted_chars"],
        1000 - o["head_chars"].as_u64().unwrap() - o["tail_chars"].as_u64().unwrap()
    );
    let cap = o["captured"].as_str().unwrap().to_string();
    assert_eq!(verify(&text, &cap, 64).unwrap()["valid"], true);
    // Plain ASCII head/tail split is byte-exact as before.
    assert!(cap.starts_with(&"a".repeat(o["head_chars"].as_u64().unwrap() as usize)));
}

#[test]
fn error_echoes_bounded_and_masked() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({"text":"a","max_chars":64})).unwrap_err();
    assert!(e.message.len() <= 200, "op echo {} chars", e.message.len());
    assert!(!e.message.contains('\u{202e}'), "bidi in echo");
    let e = handle_op(
        "capture",
        &json!({"text":"a","max_chars":64, big.clone():1}),
    )
    .unwrap_err();
    assert!(
        e.message.len() <= 200,
        "field echo {} chars",
        e.message.len()
    );
    assert!(!e.message.contains('\u{202e}'), "bidi in field echo");
}

#[test]
fn manifest_file_regenerated_and_schemas_bounded() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/bounded-capture.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "checked-in manifest stale"
    );
    for c in &manifest().contracts {
        assert_eq!(
            c.input_schema["properties"]["text"]["maxLength"],
            json!(1_000_000),
            "{}",
            c.op
        );
    }
    assert_eq!(
        manifest().contracts[1].input_schema["properties"]["captured"]["maxLength"],
        json!(1_000_000)
    );
}

#[test]
fn stdin_bounded() {
    let mut input = vec![b' '; 17 * 1024 * 1024];
    input.extend_from_slice(br#"{"op":"capture","input":{"text":"hi","max_chars":64}}"#);
    let (ok, _out, err) = run_bin(&input);
    assert!(!ok, "unbounded stdin accepted");
    assert!(err.contains("stdin"), "{err}");
}

#[test]
fn envelope_strict() {
    // Extra envelope fields were silently ignored.
    let (ok, _o, _e) =
        run_bin(br#"{"op":"capture","input":{"text":"hi","max_chars":64},"evil":1}"#);
    assert!(!ok, "extra envelope field accepted");
    // Mistyped op silently became "" (unknown op), missing input became null.
    let (ok, _o, err) = run_bin(br#"{"op":42,"input":{"text":"hi","max_chars":64}}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, _o, err) = run_bin(br#"{"op":"capture"}"#);
    assert!(!ok && err.contains("envelope"), "{err}");
    let (ok, out, _e) = run_bin(br#"{"op":"capture","input":{"text":"hi","max_chars":64}}"#);
    assert!(ok && out.contains("hi"), "{out}");
}

#[test]
fn grapheme_clusters_not_split_at_head_tail() {
    // e + combining acute repeated: the old scalar split left the head
    // ending on a bare 'e' and the tail starting with a combining mark
    // that renders onto the marker.
    let text = "e\u{301}".repeat(100);
    let o = capture(&text, 64).unwrap();
    let cap = o["captured"].as_str().unwrap();
    assert!(o["captured_chars"].as_u64().unwrap() <= 64);
    let close = cap.rfind(']').unwrap();
    let tail = &cap[close + 1..];
    assert!(
        !tail.starts_with('\u{301}'),
        "tail starts with combining mark: {cap:?}"
    );
    let open = cap.find('[').unwrap();
    assert!(
        !cap[..open].ends_with('e'),
        "head ends mid-cluster: {cap:?}"
    );
    assert_eq!(verify(&text, cap, 64).unwrap()["valid"], true);
}
