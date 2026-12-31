//! Wave104 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_minhash::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-minhash"))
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
    let missing = format!(r#"{{"op":"{op}"}}"#);
    let (ok, _o, err) = run_bin(&[], missing.as_bytes());
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid_env.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    let (ok, _o, _e) = run_bin(&[], &extra);
    assert!(!ok, "extra envelope field accepted");
    let (ok, _o, _e) = run_bin(&["--bogus"], valid_env);
    assert!(!ok, "unknown CLI arg ignored");
    let (ok, _o, _e) = run_bin(&["--manifest", "extra"], b"");
    assert!(!ok, "--manifest with extra arg accepted");
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    let (ok, _out, _e) = run_bin(&[], valid_env);
    assert!(ok, "valid envelope refused");
}
fn echo_bundle(op: &str, mut v: serde_json::Value) {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    v[big] = json!(1);
    let e = handle_op(op, &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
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

#[test]
fn valid_semantics_preserved_wave104() {
    let o = handle_op("signature", &json!({"tokens":["a","b","a"],"k":8})).unwrap();
    assert_eq!(o["k"], json!(8));
    assert_eq!(o["n_tokens"], json!(2));
    assert_eq!(o["signature"].as_array().unwrap().len(), 8);
    let s = handle_op("similarity", &json!({"a":["x","y"],"b":["x","y"],"k":16})).unwrap();
    assert_eq!(s["similarity"], json!(1.0));
    let sh = handle_op("shingles", &json!({"text":"a b c d","width":2})).unwrap();
    assert_eq!(sh["shingles"], json!(["a b", "b c", "c d"]));
    let e = handle_op("signature", &json!({"tokens":[],"k":4})).unwrap();
    assert_eq!(e["n_tokens"], json!(0));
}
#[test]
fn error_echoes_bounded_and_masked_wave104() {
    echo_bundle("shingles", json!({"text":"a b"}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave104() {
    manifest_file_current("minhash.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["tokens"]["maxItems"],
        json!(100000)
    );
    assert_eq!(c[0].input_schema["properties"]["k"]["default"], json!(128));
    assert_eq!(
        c[0].input_schema["properties"]["width"]["default"],
        json!(5)
    );
    assert_eq!(
        c[1].input_schema["properties"]["sig_a"]["items"]["type"],
        json!("integer")
    );
    assert_eq!(
        c[1].input_schema["properties"]["sig_a"]["items"]["minimum"],
        json!(0)
    );
}
#[test]
fn binary_surface_bounded_wave104() {
    binary_bundle(
        br#"{"op":"shingles","input":{"text":"a b c","width":2}}"#,
        "shingles",
    );
}
#[test]
fn canonical_token_identity_wave104() {
    // Tokens rejected whitespace/control but not invisible/bidi:
    // a lookalike token was a distinct set member beside plain.
    let v = json!({"tokens":["a","a\u{202e}"],"k":4});
    assert!(
        handle_op("signature", &v).is_err(),
        "lookalike token accepted"
    );
    let v = json!({"text":"hello wor\u{200b}ld again now","width":2});
    assert!(
        handle_op("shingles", &v).is_err(),
        "lookalike shingle word accepted"
    );
}
#[test]
fn hash_byte_work_budget_wave104() {
    // Work cap counted k*tokens, not bytes hashed: k=1000 over
    // 100 distinct ~4000-byte tokens passed the cap while
    // hashing ~400MB.
    let toks: Vec<serde_json::Value> = (0..100)
        .map(|i| json!(format!("t{i}{}", "x".repeat(4000))))
        .collect();
    let e = handle_op("signature", &json!({"tokens":toks,"k":1000})).unwrap_err();
    assert!(e.message.contains("budget"), "{}", e.message);
}
