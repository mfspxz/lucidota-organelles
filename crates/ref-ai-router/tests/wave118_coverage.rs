use ref_ai_router::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved_wave118() {
    let r = handle_op(
        "select_nvidia",
        &json!({"messages":[
        {"role":"user","content":"hi"}],"max_tokens":128}),
    )
    .unwrap();
    assert_eq!(r["model"], json!("nvidia/nemotron-3.5-bolt-e4b"));
    let r = handle_op(
        "free_catalog",
        &json!({"payload":{"data":[
        {"id":"x/model:free","pricing":{"prompt":"0","completion":"0"}}]}}),
    )
    .unwrap();
    assert_eq!(r["models"], json!(["x/model:free"]));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave118() {
    manifest_file_current("ai-router.v1.json");
    assert_eq!(schema(0, "max_tokens")["minimum"], json!(1));
    assert_eq!(schema(0, "max_tokens")["maximum"], json!(1000000));
    assert_eq!(schema(0, "max_tokens")["default"], json!(1024));
    assert_eq!(schema(0, "messages")["items"]["type"], json!("object"));
    assert_eq!(
        schema(1, "model_timeouts")["additionalProperties"]["maximum"],
        json!(3600000)
    );
    assert_eq!(schema(1, "lane_timeout_ms")["minimum"], json!(1));
    assert_eq!(schema(1, "lane_timeout_ms")["maximum"], json!(3600000));
    assert_eq!(
        schema(2, "lanes")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(schema(2, "lanes")["items"]["required"], json!(["name"]));
    assert_eq!(schema(3, "cooldown")["items"]["type"], json!("string"));
    assert_eq!(
        schema(3, "stats")["additionalProperties"]["type"],
        json!("object")
    );
    assert_eq!(schema(5, "now_ms")["minimum"], json!(0));
    assert_eq!(schema(5, "state")["additionalProperties"], json!(false));
    assert_eq!(schema(6, "msg")["maxLength"], json!(1000000));
    assert_eq!(schema(10, "ts_ms")["minimum"], json!(-62167219200000i64));
    assert_eq!(schema(10, "ts_ms")["maximum"], json!(253402300799999i64));
}
#[test]
fn binary_surface_bounded_wave118() {
    binary_bundle(br#"{"op":"week_start","input":{"ts_ms":0}}"#, "week_start");
}
#[test]
fn identity_invisibles_rejected_wave118() {
    for bad in ["model\u{202e}x", "lane\u{200b}x", "m\u{feff}x"] {
        assert!(
            handle_op("timeout", &json!({"model":bad})).is_err(),
            "model {bad:?} accepted"
        );
        assert!(
            handle_op("efficiency", &json!({"lanes":[{"name":bad}]})).is_err(),
            "lane {bad:?} accepted"
        );
    }
}
#[test]
fn free_catalog_empty_id_and_underflow_price_wave118() {
    // ":free" has no model name; a "1e-999" price underflowed to 0.0
    // and a paid model was catalogued as free.
    let r = handle_op(
        "free_catalog",
        &json!({"payload":{"data":[
        {"id":":free","pricing":{"prompt":"0","completion":"0"}}]}}),
    )
    .unwrap();
    assert_eq!(r["models"], json!(null), "{r}");
    let r = handle_op(
        "free_catalog",
        &json!({"payload":{"data":[
        {"id":"x/model:free","pricing":{"prompt":"1e-999","completion":"0"}}]}}),
    )
    .unwrap();
    assert_eq!(r["models"], json!(null), "{r}");
}
#[test]
fn efficiency_fractional_counts_rejected_wave118() {
    // latN/ok/fail are counts; fractional counts produced a score from
    // impossible telemetry instead of rejection.
    let r = handle_op(
        "efficiency",
        &json!({"lanes":[{"name":"a","stats":
        {"latN":1,"ok":0.5,"fail":0.5,"tokTotal":100,"latTotalMs":1000}}]}),
    );
    assert!(r.is_err(), "fractional counts accepted: {r:?}");
    let r = handle_op(
        "efficiency",
        &json!({"lanes":[{"name":"a","stats":
        {"latN":2,"ok":2,"fail":0,"tokTotal":100,"latTotalMs":1000}}]}),
    );
    assert!(r.is_ok(), "{r:?}");
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-ai-router"))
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
