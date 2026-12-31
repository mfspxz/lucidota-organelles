//! Wave102 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_graph_diff::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-graph-diff"))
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
fn valid_semantics_preserved_wave102() {
    let old = json!({"p":{"keep":["a"],"gone":["x"],"chg":["a"],"mult":["a","a"]}});
    let new = json!({"p":{"keep":["a"],"chg":["b"],"mult":["a"],"fresh":["y"]}});
    let o = handle_op("diff", &json!({"old":old,"new":new})).unwrap();
    assert_eq!(o["added"], json!(["p:fresh"]));
    assert_eq!(o["removed"], json!(["p:gone"]));
    assert_eq!(o["changed"], json!(["p:chg"]));
    assert_eq!(o["multiplicity"], json!(["p:mult"]));
    assert_eq!(o["exit_code"], json!(2));
}

#[test]
fn error_echoes_bounded_and_masked_wave102() {
    echo_bundle("exit_code", json!({"identical":true}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave102() {
    manifest_file_current("graph-diff.v1.json");
    let c = manifest().contracts;
    let items = &c[0].input_schema["properties"]["old"]["additionalProperties"]
        ["additionalProperties"]["items"];
    assert_eq!(items["type"], json!("string"));
    assert_eq!(items["minLength"], json!(1));
    assert_eq!(items["maxLength"], json!(4096));
}

#[test]
fn binary_surface_bounded_wave102() {
    binary_bundle(
        br#"{"op":"exit_code","input":{"identical":true}}"#,
        "exit_code",
    );
}

#[test]
fn canonical_partition_id_attr_identity_wave102() {
    // Names were non-blank/unpadded/colon-free only: invisible/bidi
    // lookalikes sat beside the plain partition/id/attr hash.
    for (old, new) in [
        (json!({"p\u{202e}":{"a":["h"]}}), json!({"p":{"a":["h"]}})),
        (json!({"p":{"a\u{200b}":["h"]}}), json!({"p":{"a":["h"]}})),
        (json!({"p":{"a":["h\u{202e}"]}}), json!({"p":{"a":["h"]}})),
    ] {
        assert!(
            handle_op("diff", &json!({"old":old,"new":new})).is_err(),
            "lookalike identity accepted"
        );
    }
}

#[test]
fn total_name_text_budget_wave102() {
    // Entry cap counted entries, not text: 3000 ids x 4096-byte
    // attr hashes cloned/sorted whole with no total budget.
    let mut ids = serde_json::Map::new();
    for i in 0..3000 {
        ids.insert(format!("id{i}"), json!(["x".repeat(4096)]));
    }
    let side = json!({"p": serde_json::Value::Object(ids)});
    let e = handle_op("diff", &json!({"old":side.clone(),"new":side})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
