//! Wave105 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_simrank::{handle_op, manifest};
use serde_json::json;
fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-simrank"))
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
fn valid_semantics_preserved_wave105() {
    let g = json!({"edges":[{"from":"prof","to":"alice"},{"from":"prof","to":"bob"}],
        "pairs":[{"a":"alice","b":"bob"}]});
    let o = handle_op("similarity", &g).unwrap();
    assert!((o["pairs"][0]["similarity"].as_f64().unwrap() - 0.8).abs() < 1e-9);
    let mut t = json!({"edges":[{"from":"prof","to":"alice"},{"from":"prof","to":"bob"}],
        "node":"alice","k":1});
    assert_eq!(
        handle_op("topk", &t).unwrap()["topk"][0]["node"],
        json!("bob")
    );
    t["k"] = json!(5);
    assert_eq!(
        handle_op("topk", &t).unwrap()["topk"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn error_echoes_bounded_and_masked_wave105() {
    echo_bundle("similarity", json!({"edges":[{"from":"a","to":"b"}]}));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave105() {
    manifest_file_current("simrank.v1.json");
    let c = manifest().contracts;
    let items = &c[0].input_schema["properties"]["edges"]["items"];
    assert_eq!(items["additionalProperties"], json!(false));
    assert_eq!(items["properties"]["from"]["maxLength"], json!(4096));
    assert_eq!(items["required"], json!(["from", "to"]));
    assert_eq!(
        c[0].input_schema["properties"]["decay"]["default"],
        json!(0.8)
    );
    assert_eq!(
        c[0].input_schema["properties"]["pairs"]["items"]["required"],
        json!(["a", "b"])
    );
}
#[test]
fn binary_surface_bounded_wave105() {
    binary_bundle(
        br#"{"op":"similarity","input":{"edges":[{"from":"a","to":"b"}]}}"#,
        "similarity",
    );
}
#[test]
fn canonical_node_identity_wave105() {
    // Node ids rejected padding but not control/invisible/bidi: a
    // lookalike was a distinct node beside the plain form.
    for bad in ["a\u{200b}", "a\u{202e}b", "a\u{0007}b"] {
        let v = json!({"edges":[{"from":bad,"to":"b"}]});
        assert!(
            handle_op("similarity", &v).is_err(),
            "lookalike node accepted: {bad:?}"
        );
    }
}
#[test]
fn total_identity_text_budget_wave105() {
    // Edge count and per-id chars were capped, total identity text was
    // not: 3000 duplicate edges x ~3900-byte ids were cloned into the
    // pair set with no total bound.
    let a = "a".repeat(3900);
    let edges: Vec<serde_json::Value> = (0..3000).map(|_| json!({"from":a,"to":"b"})).collect();
    let e = handle_op("similarity", &json!({"edges":edges})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
