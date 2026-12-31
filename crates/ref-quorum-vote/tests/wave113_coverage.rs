use ref_quorum_vote::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-quorum-vote"))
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
fn valid_semantics_preserved_wave113() {
    let out = handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
        {"vote":"AUTHORIZED","valid":true},{"vote":"AUTHORIZED","valid":true},
        {"vote":"DENIED","valid":true}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], json!("AUTHORIZED"));
    assert_eq!(
        handle_op("slug", &json!({"model":"OpenAI/GPT-OSS 20B!"})).unwrap()["slug"],
        json!("openai-gpt-oss-20b")
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave113() {
    manifest_file_current("quorum-vote.v1.json");
    assert_eq!(schema(0, "model")["maxLength"], json!(1000000));
    assert_eq!(schema(3, "type")["enum"], json!(["verdict", "answer"]));
    assert_eq!(
        schema(3, "votes")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema(3, "votes")["items"]["properties"]["valid"]["type"],
        json!("boolean")
    );
    assert_eq!(
        schema(3, "votes")["items"]["properties"]["vote"]["maxLength"],
        json!(4096)
    );
    assert_eq!(schema(4, "now_epoch")["default"], json!(0));
}
#[test]
fn binary_surface_bounded_wave113() {
    binary_bundle(br#"{"op":"slug","input":{"model":"a/b"}}"#, "slug");
}
#[test]
fn tally_ballot_values_wave113() {
    // A valid verdict outside the enum won a majority and was returned
    // as the verdict; padded normalized answers clustered as a distinct identity.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
        {"vote":"MAYBE","valid":true},{"vote":"MAYBE","valid":true},
        {"vote":"DENIED","valid":true}]})
    )
    .is_err());
    assert!(handle_op(
        "tally",
        &json!({"type":"answer","votes":[
        {"normalized":" yes","model":"m1","valid":true},
        {"normalized":" yes","model":"m2","valid":true},
        {"normalized":"no","model":"m3","valid":true}]})
    )
    .is_err());
}
#[test]
fn canonical_identity_wave113() {
    assert!(handle_op(
        "tally",
        &json!({"type":"answer","votes":[
        {"normalized":"yes","model":"m\u{202e}1","valid":true}]})
    )
    .is_err());
    assert!(handle_op(
        "job_spec",
        &json!({"ballot_id":"bal_1",
        "voter":"m\u{200b}1","prompt":"p"})
    )
    .is_err());
    assert!(handle_op(
        "job_spec",
        &json!({"ballot_id":"bal\u{2060}1",
        "voter":"m1","prompt":"p"})
    )
    .is_err());
}
#[test]
fn job_output_typed_bounded_wave113() {
    // Echoed state/actual_model/receipt id were untyped and the
    // executions/receipts arrays unbounded.
    assert!(handle_op(
        "job_output",
        &json!({"status":200,"response":
        {"job":{"state":{"x":1}}}})
    )
    .is_err());
    assert!(handle_op(
        "job_output",
        &json!({"status":200,"response":
        {"executions":[{"actual_model":{"x":1}}]}})
    )
    .is_err());
    assert!(handle_op(
        "job_output",
        &json!({"status":200,"response":
        {"receipts":[{"result":"ok","id":{"x":1},
          "decision":"{\"output\":{\"content\":\"AUTHORIZED\"}}"}]}})
    )
    .is_err());
    let many = vec![json!({}); 100_001];
    let e = handle_op(
        "job_output",
        &json!({"status":500,"response":
        {"executions": many}}),
    )
    .unwrap_err();
    assert!(e.message.contains("exceeds"), "{}", e.message);
}
