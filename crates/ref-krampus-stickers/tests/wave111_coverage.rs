use ref_krampus_stickers::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-krampus-stickers"))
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

#[test]
fn valid_semantics_preserved_wave111() {
    let o = handle_op(
        "links",
        &json!({"text":
        "see [doc](notes/a.md) and [[Target Page|the target]] plus https://example.com/x."}),
    )
    .unwrap();
    assert_eq!(o["links"].as_array().unwrap().len(), 3);
    assert_eq!(o["links"][2]["raw_target"], json!("https://example.com/x"));
    let o = handle_op("entropy", &json!({"text": "aab"})).unwrap();
    assert!((o["entropy"].as_f64().unwrap() - 0.9182958340544896).abs() < 1e-12);
    let o = handle_op("sticker_score", &json!({"value": 1, "full_scale": 4})).unwrap();
    assert_eq!(o["score"], json!(2500));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave111() {
    manifest_file_current("krampus-stickers.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[3].input_schema["properties"]["full_scale"]["minimum"],
        json!(0)
    );
    assert_eq!(
        c[4].input_schema["properties"]["features"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        c[4].input_schema["properties"]["features"]["properties"]["goal_signal"]["type"],
        json!("number")
    );
    assert_eq!(
        c[4].input_schema["properties"]["component_kind"]["default"],
        json!("")
    );
}
#[test]
fn binary_surface_bounded_wave111() {
    binary_bundle(br#"{"op":"normalize","input":{"text":"a b"}}"#, "normalize");
}
#[test]
fn url_scheme_host_case_canonical_wave111() {
    // Scheme/host are case-insensitive: the same URL in two cases was
    // extracted twice as distinct links (path case is significant).
    let o = handle_op(
        "links",
        &json!({"text":
        "HTTP://EXAMPLE.com/X and http://example.com/X and http://example.com/x"}),
    )
    .unwrap();
    let targets: Vec<&str> = o["links"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l["raw_target"].as_str().unwrap())
        .collect();
    assert_eq!(
        targets,
        vec!["http://example.com/X", "http://example.com/x"],
        "{o}"
    );
}
#[test]
fn identity_lookalikes_wave111() {
    // Bidi/invisible lookalikes in kind and link target/anchor were
    // accepted as distinct identities (only C0 controls were rejected).
    for bad in [
        "markdown\u{202e}",
        "python\u{feff}_function",
        "text\u{200b}_chunk",
    ] {
        assert!(
            handle_op(
                "river_label",
                &json!({"features": {}, "component_kind": bad})
            )
            .is_err(),
            "{bad:?} accepted as component_kind"
        );
    }
    let o = handle_op(
        "links",
        &json!({"text": "[a\u{202e}b](notes/x.md) [[Page\u{200b}]]"}),
    )
    .unwrap();
    assert_eq!(
        o["links"],
        json!([]),
        "lookalike link identities extracted: {o}"
    );
}
#[test]
fn links_truncation_disclosed_wave111() {
    // The 10000-link cap silently dropped further links with no mark.
    let text: String = (0..10_001).map(|i| format!("[[p{i}]] ")).collect();
    let o = handle_op("links", &json!({"text": text})).unwrap();
    assert_eq!(o["links"].as_array().unwrap().len(), 10_000);
    assert_eq!(o["truncated"], json!(true), "{o:.200}");
    let o = handle_op("links", &json!({"text": "[[only]]"})).unwrap();
    assert_eq!(o["truncated"], json!(false));
}
