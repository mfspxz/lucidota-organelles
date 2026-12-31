//! Wave100 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_trigram_search::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-trigram-search"))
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

#[test]
fn valid_semantics_preserved_wave100() {
    let o = handle_op(
        "search",
        &json!({"documents":[{"id":"a","text":"Capability gap detection"}],"query":"etection"}),
    )
    .unwrap();
    assert_eq!(o["matched_docs"], json!(1));
    assert_eq!(o["matches"][0]["positions"][0], json!(16));
    let o = handle_op("trigrams", &json!({"text":"Abab"})).unwrap();
    assert_eq!(o["trigrams"], json!(["aba", "bab"]));
}

#[test]
fn error_echoes_bounded_and_masked_wave100() {
    let big = "x".repeat(100_000) + "\u{202e}\u{200b}";
    let e = handle_op(&big, &json!({})).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "op echo unbounded/unmasked"
    );
    let mut v = json!({"text":"abcd"});
    v[big.clone()] = json!(1);
    let e = handle_op("trigrams", &v).unwrap_err();
    assert!(
        e.message.len() <= 200 && !e.message.contains('\u{202e}'),
        "field echo unbounded/unmasked"
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave100() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/manifests/trigram-search.v1.json"
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        file,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );

    let c = manifest().contracts;
    // Schema admitted empty documents/query/text/id; handler refuses them.
    assert_eq!(
        c[0].input_schema["properties"]["documents"]["minItems"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["query"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[0].input_schema["properties"]["documents"]["items"]["properties"]["id"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        c[1].input_schema["properties"]["text"]["minLength"],
        json!(1)
    );
}

#[test]
fn binary_surface_bounded_wave100() {
    binary_bundle(br#"{"op":"trigrams","input":{"text":"abcd"}}"#, "trigrams");
}
#[test]
fn document_id_canonical_identity_wave100() {
    for bad in ["d\u{200b}1", "d\u{202e}1", &"d".repeat(4097)] {
        assert!(
            handle_op(
                "search",
                &json!({"documents":[{"id":bad,"text":"hello"}],"query":"hell"})
            )
            .is_err(),
            "id lookalike accepted"
        );
    }
}
#[test]
fn query_not_masked_and_caps_before_clone_wave100() {
    // Documents were cloned/parsed before the query was even type-checked:
    // a mistyped query was masked by document errors.
    let e = handle_op(
        "search",
        &json!({"documents":[{"id":42,"text":"hello"}],"query":42}),
    )
    .unwrap_err();
    assert!(
        e.message.contains("query"),
        "query masked by documents: {}",
        e.message
    );
    // Document count cap must fire before cloning document strings.
    let docs: Vec<serde_json::Value> = (0..100_001)
        .map(|i| json!({"id":format!("d{i}"),"text":"hello"}))
        .collect();
    let e = handle_op("search", &json!({"documents":docs,"query":"hell"})).unwrap_err();
    assert!(e.message.contains("capped"), "{}", e.message);
}
