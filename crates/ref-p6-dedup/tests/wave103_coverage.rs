//! Wave103 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_p6_dedup::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-p6-dedup"))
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
fn valid_semantics_preserved_wave103() {
    let o = handle_op(
        "canonical_key",
        &json!({"model":" GPT-X ","config":"{\"b\":1,\"a\":2}"}),
    )
    .unwrap();
    assert_eq!(o, json!({"model":"gpt-x","config":"{\"a\":2,\"b\":1}"}));
    let o = handle_op(
        "group_by_hash",
        &json!({"refs":[
        {"content_sha256":"h1","chunk_id":"c2"},{"content_sha256":"h1","chunk_id":"c1"},
        {"content_sha256":"h2","chunk_id":"c3"}]}),
    )
    .unwrap();
    assert_eq!(
        o["tasks"][0],
        json!({"content_sha256":"h1","rep_chunk_id":"c1","members":["c1","c2"]})
    );
    assert_eq!(o["tasks"][1]["rep_chunk_id"], json!("c3"));
    let o = handle_op(
        "fan_out",
        &json!({"members":["c1","c2"],"rep_chunk_id":"c1",
        "content_sha256":"h1","model":"m","config":"{}"}),
    )
    .unwrap();
    assert_eq!(o["count"], json!(2));
    assert_eq!(o["rows"][0]["state"], json!("embedded"));
    assert_eq!(
        handle_op("is_filtered", &json!({"text":"---","scope":"separators"})).unwrap()["filtered"],
        json!(true)
    );
    assert_eq!(
        handle_op("is_filtered", &json!({"text":" x ","scope":"whitespace"})).unwrap()["filtered"],
        json!(false)
    );
    assert_eq!(
        handle_op("constants", &json!({})).unwrap()["lease_secs"],
        json!(600)
    );
}

#[test]
fn error_echoes_bounded_and_masked_wave103() {
    echo_bundle("constants", json!({}));
    // canon_config echoed the whole empty-after-trim config.
    let big = " ".repeat(100_000);
    let e = handle_op("canonical_key", &json!({"model":"m","config":big})).unwrap_err();
    assert!(
        e.message.len() <= 200,
        "config echo unbounded: {}",
        e.message.len()
    );
}

#[test]
fn manifest_file_and_schema_bounds_current_wave103() {
    manifest_file_current("p6-dedup.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[0].input_schema["properties"]["model"]["minLength"],
        json!(1)
    );
    let items = &c[1].input_schema["properties"]["refs"]["items"];
    assert_eq!(items["additionalProperties"], json!(false));
    assert_eq!(items["properties"]["chunk_id"]["maxLength"], json!(4096));
}

#[test]
fn binary_surface_bounded_wave103() {
    binary_bundle(br#"{"op":"constants","input":{}}"#, "constants");
}

#[test]
fn canonical_identity_wave103() {
    // Hash/chunk/model/member were trimmed + byte-capped only: a
    // bidi lookalike chunk evaded duplicate detection beside the
    // plain chunk, and lookalike hashes split one group in two.
    let v = json!({"refs":[{"content_sha256":"h","chunk_id":"c"},
                            {"content_sha256":"h","chunk_id":"c\u{202e}"}]});
    assert!(
        handle_op("group_by_hash", &v).is_err(),
        "lookalike chunk accepted"
    );
    let v = json!({"refs":[{"content_sha256":"h\u{200b}","chunk_id":"c"}]});
    assert!(
        handle_op("group_by_hash", &v).is_err(),
        "lookalike hash accepted"
    );
    let v = json!({"members":["c1","c2\u{202e}"],"rep_chunk_id":"c1",
                   "content_sha256":"h","model":"m","config":"{}"});
    assert!(
        handle_op("fan_out", &v).is_err(),
        "lookalike member accepted"
    );
}

#[test]
fn total_ref_text_budget_wave103() {
    // Entry cap counted refs, not text: 3000 refs x ~3900-byte
    // hash+chunk were cloned into the map/output with no total
    // budget (~23MB here, ~800MB at the caps).
    let refs: Vec<serde_json::Value> = (0..3000)
        .map(|i| {
            json!({
        "content_sha256": format!("h{i:05}") + &"x".repeat(3900),
        "chunk_id": format!("c{i:05}") + &"y".repeat(3900)})
        })
        .collect();
    let e = handle_op("group_by_hash", &json!({"refs":refs})).unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
