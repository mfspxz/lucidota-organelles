//! Wave106 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_label_propagation::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-label-propagation"))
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
fn valid_semantics_preserved_wave106() {
    let g = json!({"edges":[
        {"a":"a1","b":"a2"},{"a":"a2","b":"a3"},{"a":"a1","b":"a3"},
        {"a":"b1","b":"b2"},{"a":"b2","b":"b3"},{"a":"b1","b":"b3"},
        {"a":"a3","b":"b1"}]});
    let o = handle_op("communities", &g).unwrap();
    assert_eq!(o["community_count"], json!(2));
    let mut inp = g.clone();
    inp["communities"] = json!([["a1", "a2", "a3"], ["b1", "b2", "b3"]]);
    let o = handle_op("score", &inp).unwrap();
    assert!((o["modularity"].as_f64().unwrap() - 0.357142857142857).abs() < 1e-9);
}
#[test]
fn error_echoes_bounded_and_masked_wave106() {
    echo_bundle("communities", json!({"edges":[{"a":"x","b":"y"}]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave106() {
    manifest_file_current("label-propagation.v1.json");
    let c = manifest().contracts;
    let items = &c[0].input_schema["properties"]["edges"]["items"];
    assert_eq!(items["additionalProperties"], json!(false));
    assert_eq!(items["required"], json!(["a", "b"]));
    assert_eq!(items["properties"]["weight"]["minimum"], json!(0));
    assert_eq!(
        c[0].input_schema["properties"]["max_iter"]["default"],
        json!(100)
    );
    assert_eq!(
        c[0].input_schema["properties"]["nodes"]["items"]["minLength"],
        json!(1)
    );
    assert_eq!(
        c[1].input_schema["properties"]["communities"]["items"]["minItems"],
        json!(1)
    );
}
#[test]
fn binary_surface_bounded_wave106() {
    binary_bundle(
        br#"{"op":"communities","input":{"edges":[{"a":"x","b":"y"}]}}"#,
        "communities",
    );
}
#[test]
fn canonical_node_identity_wave106() {
    // Node ids rejected control but not invisible/bidi lookalikes.
    for bad in ["a\u{200b}", "a\u{202e}b", "a\u{2060}b"] {
        let v = json!({"edges":[{"a":bad,"b":"b"}]});
        assert!(
            handle_op("communities", &v).is_err(),
            "lookalike node accepted: {bad:?}"
        );
    }
}
#[test]
fn total_identity_text_budget_wave106() {
    // Edge/node counts and per-id chars were capped, total identity text
    // was not: 3000 edges x ~3900-byte ids cloned into set/map unbounded.
    let a = "a".repeat(3900);
    let edges: Vec<serde_json::Value> = (0..3000).map(|_| json!({"a":a,"b":"b"})).collect();
    let e = handle_op("communities", &json!({"edges":edges})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
