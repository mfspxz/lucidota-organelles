use ref_ternary_router::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ternary-router"))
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
fn valid_semantics_preserved_wave109() {
    let o = handle_op("route_packet", &json!({"packet":{"text_surface":"hello","normalized_intent":"greet","source":"cli"},"route":{"target":"cpu"}})).unwrap();
    assert_eq!(o["backend_text"], json!("hello"));
    assert_eq!(o["backend_intent"], json!("greet"));
    assert_eq!(o["route"]["engine_channel"], json!("cpu_fairyfuse_ternary"));
    assert_eq!(o["route"]["outbound_state"], json!("draft_only"));
    let o = handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":3,"pid":42,"status":"ok"}),
    )
    .unwrap();
    assert_eq!(o["always_on"], json!(true));
    assert_eq!(
        handle_op("parse_context", &json!({"text":"{\"a\":1}"})).unwrap()["context"],
        json!({"a":1})
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave109() {
    manifest_file_current("ternary-router.v1.json");
    let c = manifest().contracts;
    let packet = &c[1].input_schema["properties"]["packet"];
    assert_eq!(packet["additionalProperties"], json!(false));
    assert_eq!(
        packet["properties"]["text_surface"]["maxLength"],
        json!(1000000)
    );
    assert_eq!(
        packet["properties"]["normalized_intent"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        packet["properties"]["ontology_terms"]["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(
        packet["properties"]["ontology_terms"]["maxItems"],
        json!(100000)
    );
    assert_eq!(
        c[2].input_schema["properties"]["created_at"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[2].input_schema["properties"]["cycle"]["maximum"],
        json!(9007199254740991u64)
    );
    assert_eq!(
        c[2].input_schema["properties"]["pid"]["maximum"],
        json!(9007199254740991u64)
    );
}
#[test]
fn binary_surface_bounded_wave109() {
    binary_bundle(
        br#"{"op":"heartbeat","input":{"created_at":"t","cycle":1,"pid":2,"status":"ok"}}"#,
        "heartbeat",
    );
}
#[test]
fn identity_lookalikes_and_exact_ints_wave109() {
    // Control-only identity checks let bidi/invisible lookalikes through as
    // distinct intents/sources/terms/statuses.
    for pkt in [
        json!({"intent":"greet\u{202e}"}),
        json!({"source":"cli\u{200b}"}),
        json!({"source_ref":"ref\u{2060}"}),
        json!({"epistemic_flag":"proven\u{feff}"}),
        json!({"ontology_terms":["term\u{202a}"]}),
    ] {
        assert!(
            handle_op("route_packet", &json!({"packet":pkt,"route":{}})).is_err(),
            "{pkt}"
        );
    }
    assert!(handle_op(
        "heartbeat",
        &json!({"created_at":"t\u{200b}","cycle":1,"pid":2,"status":"ok"})
    )
    .is_err());
    assert!(handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":1,"pid":2,"status":"ok\u{202e}"})
    )
    .is_err());
    // cycle/pid beyond 2^53 lose integer identity in JSON consumers.
    assert!(handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":9007199254740993u64,"pid":2,"status":"ok"})
    )
    .is_err());
    assert!(handle_op(
        "heartbeat",
        &json!({"created_at":"t","cycle":1,"pid":9007199254740993u64,"status":"ok"})
    )
    .is_err());
}
#[test]
fn ontology_total_budget_wave109() {
    // 300 terms x 4096 chars cloned into backend_context: per-term cap but
    // no total budget (route/payload already have one).
    let terms: Vec<String> = (0..300)
        .map(|i| format!("{i:04}{}", "x".repeat(4092)))
        .collect();
    assert!(handle_op(
        "route_packet",
        &json!({"packet":{"ontology_terms":terms},"route":{}})
    )
    .is_err());
}
#[test]
fn parse_context_duplicate_keys_and_budget_wave109() {
    // Duplicate keys silently kept the last value.
    assert!(handle_op("parse_context", &json!({"text":"{\"a\":1,\"a\":2}"})).is_err());
    assert!(handle_op(
        "parse_context",
        &json!({"text":"{\"a\":{\"b\":1,\"\\u0062\":2}}"})
    )
    .is_err());
    // Parsed context had no node budget, unlike route/payload passthroughs.
    let wide = format!("{{\"a\":[{}]}}", vec!["0"; 100_001].join(","));
    assert!(handle_op("parse_context", &json!({"text":wide})).is_err());
}
