//! Wave98 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_semantic_neighbors::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-semantic-neighbors"))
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

#[test]
fn valid_semantics_preserved_wave98() {
    let o = handle_op("cosine", &json!({"a":[1,0],"b":[0,1]})).unwrap();
    assert_eq!(o["cosine"], json!(0.0));
    let o = handle_op(
        "neighbors",
        &json!({"documents":{"a":[1,0],"b":[1,0],"c":[0,1]},"doc_id":"a","k":1}),
    )
    .unwrap();
    assert_eq!(o["neighbors"][0]["id"], json!("b"));
    assert_eq!(o["neighbors"][0]["score"], json!(1.0));
}

#[test]
fn error_echoes_bounded_and_masked_wave98() {
    // Unknown op/field were echoed whole: unbounded length, bidi/format
    // characters passed through into error text.
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"a":[1,0],"b":[0,1]});
    v[big.clone()] = json!(1);
    let e = handle_op("cosine", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave98() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/semantic-neighbors.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    // documents values were schema-untyped and empty cosine vectors
    // schema-admitted though the handler refuses both.
    let m = manifest();
    let docs = &m.contracts[0].input_schema["properties"]["documents"];
    assert_eq!(
        docs["additionalProperties"]["items"]["type"],
        json!("number")
    );
    assert_eq!(docs["additionalProperties"]["minItems"], json!(1));
    let cos = &m.contracts[1].input_schema["properties"];
    assert_eq!(cos["a"]["minItems"], json!(1));
    assert_eq!(cos["b"]["minItems"], json!(1));
}

#[test]
fn stdin_capped_wave98() {
    // Binary read stdin unbounded before parsing.
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(br#"{"op":"cosine","input":{"a":[1,0],"b":[0,1]}}"#);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
}

#[test]
fn envelope_exact_wave98() {
    // Mistyped op became "", missing input became null, extra envelope
    // fields were ignored.
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"cosine"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = br#"{"op":"cosine","input":{"a":[1,0],"b":[0,1]}}"#.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, out, _e) = run_bin(&[], br#"{"op":"cosine","input":{"a":[1,0],"b":[0,1]}}"#);
    assert!(ok && out.contains("cosine"), "{out}");
}

#[test]
fn cli_args_refused_wave98() {
    // Unknown CLI args were ignored; --manifest with trailing junk
    // still printed the manifest.
    let (ok, _o, _e) = run_bin(
        &["--bogus"],
        br#"{"op":"cosine","input":{"a":[1,0],"b":[0,1]}}"#,
    );
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
}
