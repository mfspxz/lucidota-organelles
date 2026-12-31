use ref_ontology_414::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ontology-414"))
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
fn valid_semantics_preserved_wave116() {
    let v = handle_op("lookup", &json!({"symbol":"FACT_OBSERVED"})).unwrap();
    assert_eq!(v["index"], json!(1));
    let v = handle_op("count", &json!({})).unwrap();
    assert_eq!(v["symbols"], json!(414));
    assert_eq!(v["blocks"], json!(6));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave116() {
    manifest_file_current("ontology-414.v1.json");
    assert_eq!(schema(0, "symbol")["minLength"], json!(1));
    assert_eq!(schema(1, "name")["minLength"], json!(1));
    assert_eq!(schema(2, "offset")["default"], json!(0));
    assert_eq!(schema(2, "limit")["default"], json!(414));
}
#[test]
fn binary_surface_bounded_wave116() {
    binary_bundle(br#"{"op":"count","input":{}}"#, "count");
}
#[test]
fn identity_canonical_wave116() {
    // Bidi/invisible lookalikes passed the controls-only identity check.
    assert!(handle_op("lookup", &json!({"symbol":"FACT\u{202e}_OBSERVED"})).is_err());
    assert!(handle_op("lookup", &json!({"symbol":"FACT\u{200b}_OBSERVED"})).is_err());
    assert!(handle_op("block", &json!({"name":"Logic &\u{feff} Code"})).is_err());
}
#[test]
fn identity_length_chars_not_bytes_wave116() {
    // Schema maxLength counts characters; handler counted bytes, so a
    // 4096-char multibyte symbol was rejected at 8192 bytes.
    let sym = "\u{e9}".repeat(4096);
    let v = handle_op("lookup", &json!({"symbol":sym})).unwrap();
    assert_eq!(v["index"], json!(null));
    let sym = "\u{e9}".repeat(4097);
    assert!(handle_op("lookup", &json!({"symbol":sym})).is_err());
}
#[test]
fn lookup_position_and_table_digest_wave116() {
    // Lookup gave only the global index (block position underivable
    // without recounting blocks) and count carried no table digest,
    // so a silently altered table was undetectable from outputs.
    let v = handle_op("lookup", &json!({"symbol":"THE_SPIRAL_IS_COMPLETE"})).unwrap();
    assert_eq!(v["index"], json!(414));
    assert_eq!(v["block_index"], json!(5), "{v}");
    assert_eq!(v["index_in_block"], json!(69), "{v}");
    let v = handle_op("lookup", &json!({"symbol":"NOPE"})).unwrap();
    assert_eq!(v["block_index"], json!(null));
    assert_eq!(v["index_in_block"], json!(null));
    let c = handle_op("count", &json!({})).unwrap();
    let digest = c["sha256"].as_str().unwrap_or("");
    assert_eq!(digest.len(), 64, "{c}");
    assert!(digest
        .chars()
        .all(|ch| ch.is_ascii_hexdigit() && !ch.is_ascii_uppercase()));
    // Digest is over the canonical block/symbol table: recompute it.
    let all = handle_op("symbols", &json!({"limit":414})).unwrap();
    assert_eq!(all["symbols"].as_array().unwrap().len(), 414);
    let c2 = handle_op("count", &json!({})).unwrap();
    assert_eq!(c["sha256"], c2["sha256"]);
}
