use ref_endpoint_breaker::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-endpoint-breaker"))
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
fn valid_semantics_preserved_wave115() {
    let v = handle_op("record", &json!({"success":false,"breaker":{"failures":2}})).unwrap();
    assert_eq!(v["open"], json!(true));
    assert_eq!(
        handle_op("pool_available", &json!({"endpoints":[]})).unwrap()["available"],
        json!([])
    );
}
#[test]
fn manifest_file_and_schema_bounds_current_wave115() {
    manifest_file_current("endpoint-breaker.v1.json");
    assert_eq!(schema(0, "breaker")["type"], json!("object"));
    assert_eq!(schema(0, "breaker")["additionalProperties"], json!(false));
    assert_eq!(
        schema(0, "breaker")["properties"]["failure_threshold"]["minimum"],
        json!(1)
    );
    assert_eq!(
        schema(0, "breaker")["properties"]["failures"]["minimum"],
        json!(0)
    );
    assert_eq!(schema(0, "failure_threshold")["minimum"], json!(1));
    assert_eq!(schema(0, "event_at")["maxLength"], json!(4096));
    assert_eq!(schema(1, "endpoints")["items"]["type"], json!("string"));
    assert_eq!(schema(1, "endpoints")["items"]["maxLength"], json!(4096));
    assert_eq!(schema(2, "record")["additionalProperties"], json!(false));
    assert_eq!(
        schema(2, "record")["required"],
        json!(["engine_id", "success"])
    );
    assert_eq!(schema(2, "task_class")["maxLength"], json!(4096));
    assert_eq!(schema(3, "generated_at")["maxLength"], json!(4096));
}
#[test]
fn binary_surface_bounded_wave115() {
    binary_bundle(br#"{"op":"record","input":{"success":true}}"#, "record");
}
#[test]
fn canonical_identity_wave115() {
    for id in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        assert!(
            handle_op("pool_available", &json!({"endpoints":[id]})).is_err(),
            "{id:?}"
        );
        assert!(
            handle_op("record", &json!({"success":true,"event_at":id})).is_err(),
            "{id:?}"
        );
    }
}
#[test]
fn failure_does_not_close_open_breaker_wave115() {
    // Open with failures below threshold: a further failure closed it.
    let v = handle_op(
        "record",
        &json!({"success":false,
        "breaker":{"failure_threshold":3,"failures":0,"open":true}}),
    )
    .unwrap();
    assert_eq!(v["failures"], json!(1));
    assert_eq!(v["open"], json!(true));
    assert_eq!(v["allow"], json!(false));
}
#[test]
fn select_breakers_always_object_wave115() {
    let v = handle_op("select", &json!({})).unwrap();
    assert_eq!(v["breakers"], json!({}));
    let v = handle_op(
        "plan",
        &json!({"breakers":{"gpu_q4_deepseek":
        {"failure_threshold":3,"failures":3,"open":false}}}),
    )
    .unwrap();
    assert_eq!(v["breakers"]["gpu_q4_deepseek"]["open"], json!(true));
    assert_eq!(v["breakers"]["gpu_q4_deepseek"]["allow"], json!(false));
}
