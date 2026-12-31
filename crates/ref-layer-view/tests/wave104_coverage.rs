//! Wave104 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_layer_view::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-layer-view"))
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
    let o = handle_op("canonical_id", &json!({"pairs":[["b","2"],["a","1"]]})).unwrap();
    assert_eq!(o["canonical"], json!("{\"a\":\"1\",\"b\":\"2\"}"));
    assert_eq!(
        handle_op("month_to_quarter", &json!({"month":"2026-11"})).unwrap()["quarter"],
        json!("2026-Q4")
    );
    let r = handle_op("month_range", &json!({"min":"2026-12","max":"2027-02"})).unwrap();
    assert_eq!(r["months"], json!(["2026-12", "2027-01", "2027-02"]));
    let d = handle_op(
        "derive_stats",
        &json!({
        "nodes":[{"id":"a","type":"document"},{"id":"b"}],
        "edges":[{"subject":"a","object":"ghost","predicate":"knows","timestamp":"2026"}]}),
    )
    .unwrap();
    assert_eq!(d["entity_nodes"], json!(1));
    assert_eq!(d["dangling_objects"], json!(1));
    assert_eq!(d["edges_with_timestamps"], json!(1));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave104() {
    manifest_file_current("layer-view.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["pairs"]["items"]["maxItems"],
        json!(2)
    );
    assert_eq!(
        c[2].input_schema["properties"]["min"]["minLength"],
        json!(7)
    );
    let nodes = &c[3].input_schema["properties"]["nodes"]["items"];
    assert_eq!(nodes["properties"]["id"]["maxLength"], json!(4096));
    let edges = &c[3].input_schema["properties"]["edges"]["items"];
    assert_eq!(edges["properties"]["predicate"]["maxLength"], json!(4096));
    assert_eq!(edges["required"], json!(["subject", "object", "predicate"]));
}
#[test]
fn binary_surface_bounded_wave104() {
    binary_bundle(
        br#"{"op":"month_to_quarter","input":{"month":"2026-11"}}"#,
        "month_to_quarter",
    );
}
#[test]
fn canonical_identity_wave104() {
    // ident rejected control but not invisible/bidi: lookalike
    // keys/ids/predicates were distinct identities beside plain.
    assert!(
        handle_op(
            "canonical_id",
            &json!({"pairs":[["a","1"],["a\u{202e}","2"]]})
        )
        .is_err(),
        "lookalike key accepted"
    );
    let d = handle_op(
        "derive_stats",
        &json!({
        "nodes":[{"id":"a"},{"id":"a\u{200b}"}],"edges":[]}),
    );
    assert!(d.is_err(), "lookalike node id accepted");
    let d = handle_op(
        "derive_stats",
        &json!({
        "nodes":[{"id":"a"}],
        "edges":[{"subject":"a","object":"a","predicate":"knows\u{202e}"}]}),
    );
    assert!(d.is_err(), "lookalike predicate accepted");
}
#[test]
fn total_identity_text_budget_wave104() {
    // Node/edge counts and per-id chars were capped, total
    // identity text was not: 3000 nodes x ~3900-byte ids cloned
    // into the id set with no total bound.
    let nodes: Vec<serde_json::Value> = (0..3000)
        .map(|i| json!({"id": format!("n{i}{}", "x".repeat(3900))}))
        .collect();
    let e = handle_op("derive_stats", &json!({"nodes":nodes,"edges":[]})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
#[test]
fn canonical_key_order_utf16_wave104() {
    // Canonical JSON key order is UTF-16 code-unit order
    // (RFC 8785): U+10000 (surrogates D800 DC00) sorts before
    // U+E000; byte order put U+E000 first, so the id was not
    // the canonical id.
    let o = handle_op(
        "canonical_id",
        &json!({"pairs":[["\u{e000}","bmp"],["\u{10000}","astral"]]}),
    )
    .unwrap();
    let canon = o["canonical"].as_str().unwrap();
    assert!(
        canon.find("astral").unwrap() < canon.find("bmp").unwrap(),
        "{canon}"
    );
}
