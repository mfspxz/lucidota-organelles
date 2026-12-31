use ref_percyphon_comms::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-percyphon-comms"))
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

fn row(patch: serde_json::Value) -> serde_json::Value {
    let mut r = json!({"vuuid":"v1","name":"n","persona":null,"alias":null,
        "ternary_state":"0","relevance_confidence_bps":100,"seed":1,
        "authority":"a","slots":[1,2]});
    for (k, v) in patch.as_object().unwrap() {
        r[k] = v.clone();
    }
    r
}
#[test]
fn valid_semantics_preserved_wave115() {
    let v = handle_op("classify", &json!({"text":"wireguard kill switch"})).unwrap();
    assert_eq!(v["pattern_class"], json!("vpn"));
    assert_eq!(v["confidence_bps"], json!(50));
    let v = handle_op("enrich", &json!({"row":row(json!({})),"text":"wireguard"})).unwrap();
    assert_eq!(v["slot_count"], json!(2));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave115() {
    manifest_file_current("percyphon-comms.v1.json");
    assert_eq!(schema(1, "texts")["items"]["type"], json!("string"));
    assert_eq!(schema(1, "texts")["items"]["maxLength"], json!(1000000));
    assert_eq!(schema(2, "row")["type"], json!("object"));
    assert_eq!(
        schema(2, "row")["required"],
        json!([
            "vuuid",
            "name",
            "persona",
            "alias",
            "ternary_state",
            "relevance_confidence_bps",
            "seed",
            "authority",
            "slots"
        ])
    );
    assert_eq!(
        schema(2, "row")["properties"]["vuuid"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        schema(2, "row")["properties"]["relevance_confidence_bps"]["maximum"],
        json!(10000)
    );
    assert_eq!(
        schema(2, "row")["properties"]["slots"]["maxItems"],
        json!(100000)
    );
}
#[test]
fn binary_surface_bounded_wave115() {
    binary_bundle(
        br#"{"op":"classify","input":{"text":"wireguard"}}"#,
        "classify",
    );
}
#[test]
fn canonical_identity_wave115() {
    for id in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        assert!(
            handle_op(
                "enrich",
                &json!({"row":row(json!({"vuuid":id})),"text":"x"})
            )
            .is_err(),
            "{id:?}"
        );
        assert!(
            handle_op("enrich", &json!({"row":row(json!({"name":id})),"text":"x"})).is_err(),
            "{id:?}"
        );
    }
}
#[test]
fn snippet_grapheme_clusters_wave115() {
    // Char truncation split a ZWJ emoji at the 200-char snippet cap.
    // (Substring keyword matching is pinned by wave82 guard, kept.)
    let text = format!(
        "{}\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}b",
        "a".repeat(199)
    );
    let v = handle_op("enrich", &json!({"row":row(json!({})),"text":text})).unwrap();
    let snippet = v["enriched_text_snippet"].as_str().unwrap();
    assert!(
        snippet.ends_with("\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}"),
        "{snippet:?}"
    );
    let v = handle_op("classify", &json!({"text":"legendary"})).unwrap();
    assert_eq!(v["pattern_class"], json!("identity_change"));
}
#[test]
fn row_element_budget_wave115() {
    // Char budget counted no elements: millions of nested slot values
    // were traversed unbudgeted.
    let big = json!({"row": row(json!({"slots":[vec![0; 2_000_000]]})), "text":"x"});
    assert!(handle_op("enrich", &big).is_err());
}
