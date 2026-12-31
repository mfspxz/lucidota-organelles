use ref_model_vram::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-model-vram"))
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
fn valid_semantics_preserved_wave117() {
    let v = handle_op("plan", &json!({"payload":{}})).unwrap();
    assert_eq!(v["decision"], json!("allow"));
    let v = handle_op(
        "token_ceiling",
        &json!({"payload":{"tags":["mtime_snapshot"]}}),
    )
    .unwrap();
    assert_eq!(v["ceiling"], json!(256));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave117() {
    manifest_file_current("model-vram.v1.json");
    for c in 0..4 {
        assert_eq!(
            schema(c, "manifests")["items"]["additionalProperties"],
            json!(false)
        );
        assert_eq!(
            schema(c, "manifests")["items"]["required"],
            json!(["adapter_id"])
        );
        assert_eq!(
            schema(c, "manifests")["items"]["properties"]["adapter_id"]["maxLength"],
            json!(4096)
        );
        assert_eq!(
            schema(c, "manifests")["items"]["properties"]["hot_swap_ready"]["type"],
            json!("boolean")
        );
        assert_eq!(
            schema(c, "manifests")["items"]["properties"]["adapter_gguf_paths"]["items"]["type"],
            json!("string")
        );
    }
}
#[test]
fn binary_surface_bounded_wave117() {
    binary_bundle(
        br#"{"op":"token_ceiling","input":{"payload":{}}}"#,
        "token_ceiling",
    );
}
#[test]
fn identity_canonical_wave117() {
    assert!(handle_op("plan", &json!({"payload":{"model_id":"m\u{202e}"}})).is_err());
    assert!(handle_op(
        "plan",
        &json!({"payload":{},
        "manifests":[{"adapter_id":"a\u{200b}"}]})
    )
    .is_err());
    assert!(handle_op(
        "plan",
        &json!({"payload":{},
        "manifests":[{"adapter_id":"a","adapter_gguf_paths":["x\u{feff}.gguf"]}]})
    )
    .is_err());
    assert!(handle_op("plan", &json!({"payload":{"model_id":"m"}})).is_ok());
}
#[test]
fn gpu_free_cannot_exceed_total_wave117() {
    assert!(handle_op(
        "plan",
        &json!({"payload":
        {"gpu_total_mb":4096,"gpu_free_mb":8192}})
    )
    .is_err());
    assert!(handle_op(
        "plan",
        &json!({"payload":
        {"gpu_total_mb":4096,"gpu_free_mb":4096}})
    )
    .is_ok());
}
#[test]
fn embedding_not_overbooked_wave117() {
    // 2000MB embedding fits max_resident alone but not beside the
    // 1800MB resident base (remaining 1528MB); it flashed anyway.
    let v = handle_op(
        "plan",
        &json!({"payload":{
        "budget_vram_mb":4096,"vram_reserve_mb":768,
        "embedding_requested":true,"embedding_model_vram_mb":2000}}),
    )
    .unwrap();
    let emb = v["slots"].as_array().unwrap().last().unwrap();
    assert_eq!(emb["action"], json!("defer_embedding"), "{v}");
    assert_eq!(v["decision"], json!("defer"), "{v}");
    // Oversize alone still rejects; fitting embedding still flashes.
    let v = handle_op(
        "plan",
        &json!({"payload":{
        "embedding_requested":true,"embedding_model_vram_mb":99999}}),
    )
    .unwrap();
    assert_eq!(
        v["slots"].as_array().unwrap().last().unwrap()["action"],
        json!("reject_slot")
    );
    let v = handle_op(
        "plan",
        &json!({"payload":{
        "embedding_requested":true,"embedding_model_vram_mb":384}}),
    )
    .unwrap();
    assert_eq!(
        v["slots"].as_array().unwrap().last().unwrap()["action"],
        json!("flash_embedding_then_evict")
    );
}
