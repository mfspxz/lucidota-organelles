//! Wave101 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_perceptual_dedupe::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-perceptual-dedupe"))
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
fn valid_semantics_preserved_wave101() {
    assert_eq!(
        handle_op("dhash", &json!({"values":[5,3,4,1,2]})).unwrap()["hash"],
        json!("10")
    );
    assert_eq!(
        handle_op("phash", &json!({"values":[10,0,10,0]})).unwrap()["hash"],
        json!(10)
    );
    let c = handle_op("cluster", &json!({"hashes":{"a":0,"b":1,"c":255}})).unwrap();
    assert_eq!(c["n_clusters"], 2);
}
#[test]
fn error_echoes_bounded_and_masked_wave101() {
    echo_bundle("hamming", json!({"a":1,"b":2}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave101() {
    manifest_file_current("perceptual-dedupe.v1.json");
    let c = manifest().contracts;
    // hashes was a bare object in schema; handler caps it at 100000
    // canonical names with u64 values.
    let hashes = &c[3].input_schema["properties"]["hashes"];
    assert_eq!(hashes["additionalProperties"]["type"], json!("integer"));
    assert_eq!(hashes["additionalProperties"]["minimum"], json!(0));
}
#[test]
fn binary_surface_bounded_wave101() {
    binary_bundle(br#"{"op":"hamming","input":{"a":10,"b":3}}"#, "hamming");
}
#[test]
fn cluster_name_canonical_identity_wave101() {
    // Hash names were non-empty/unpadded only: invisible/bidi/
    // unbounded lookalikes clustered beside the plain name.
    for bad in ["a\u{200b}", "a\u{202e}b"] {
        let mut hashes = serde_json::Map::new();
        hashes.insert("a".into(), json!(0));
        hashes.insert(bad.into(), json!(1));
        assert!(
            handle_op("cluster", &json!({"hashes":hashes})).is_err(),
            "cluster name lookalike accepted"
        );
    }
    let long = "n".repeat(4097);
    let mut hashes = serde_json::Map::new();
    hashes.insert(long, json!(0));
    assert!(
        handle_op("cluster", &json!({"hashes":hashes})).is_err(),
        "unbounded cluster name accepted"
    );
}
#[test]
fn values_cap_before_conversion_wave101() {
    // Values were converted whole before the cap, so a mistyped
    // element past the cap masked the cap error (and unbounded
    // direct-API arrays were converted before refusal).
    let mut values: Vec<serde_json::Value> = vec![json!(1.0); 100_000];
    values.push(json!("x"));
    let e = handle_op("dhash", &json!({"values":values})).unwrap_err();
    assert!(e.message.contains("exceeds 100000"), "{}", e.message);
    let mut values: Vec<serde_json::Value> = vec![json!(1.0); 64];
    values.push(json!("x"));
    let e = handle_op("phash", &json!({"values":values})).unwrap_err();
    assert!(e.message.contains("1..=64"), "{}", e.message);
}
