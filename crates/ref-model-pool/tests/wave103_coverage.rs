//! Wave103 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_model_pool::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-model-pool"))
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
    let o = handle_op("tiers", &json!({})).unwrap();
    assert_eq!(
        o["tiers"][0],
        json!({"name":"qwen-0.5b","ram_mb":512,"tier":"T1"})
    );
    assert_eq!(o["tiers"].as_array().unwrap().len(), 4);
    let o = handle_op(
        "simulate",
        &json!({"actions":[
        {"action":"load","model":"qwen-0.5b"},
        {"action":"is_loaded","model":"qwen-0.5b"},
        {"action":"load","model":"qwen-7b"}]}),
    )
    .unwrap();
    assert_eq!(o["results"][1]["is_loaded"], json!(true));
    assert_eq!(o["used_mb"], json!(512));
    assert!(o["results"][2]["error"].as_str().unwrap().contains("RAM"));
    let o = handle_op(
        "simulate",
        &json!({"ram_ceiling_mb":3000,"actions":[
        {"action":"load","model":"reasoning-t2"},
        {"action":"load_with_eviction","model":"tool-t2"}]}),
    )
    .unwrap();
    assert_eq!(o["results"][1]["evicted"], json!(["reasoning-t2"]));
    assert_eq!(o["used_mb"], json!(2600));
}

#[test]
fn error_echoes_bounded_and_masked_wave103() {
    echo_bundle("tiers", json!({}));
}

#[test]
fn manifest_file_and_schema_bounds_current_wave103() {
    manifest_file_current("model-pool.v1.json");
    let c = manifest().contracts;
    assert_eq!(
        c[1].input_schema["properties"]["ram_ceiling_mb"]["default"],
        json!(6000)
    );
    let items = &c[1].input_schema["properties"]["actions"]["items"];
    assert_eq!(items["additionalProperties"], json!(false));
    assert_eq!(items["properties"]["action"]["enum"][0], json!("is_loaded"));
}

#[test]
fn binary_surface_bounded_wave103() {
    binary_bundle(br#"{"op":"tiers","input":{}}"#, "tiers");
}

#[test]
fn canonical_model_identity_wave103() {
    // Custom model names were non-blank/unpadded/<=4096 chars
    // only: a bidi lookalike was a distinct resident beside the
    // plain name.
    let v = json!({"actions":[
        {"action":"load","model":{"name":"m","ram_mb":1,"tier":"T1"}},
        {"action":"load","model":{"name":"m\u{202e}","ram_mb":1,"tier":"T1"}}]});
    assert!(
        handle_op("simulate", &v).is_err(),
        "lookalike model accepted"
    );
}

#[test]
fn total_action_text_budget_wave103() {
    // Action count was capped, action text was not: 3000 actions
    // x ~3900-byte names were cloned into results/loaded with no
    // total budget.
    let actions: Vec<serde_json::Value> = (0..3000)
        .map(|i| {
            json!({
        "action":"load","model":{"name":format!("m{i:05}") + &"x".repeat(3900),
        "ram_mb":1,"tier":"T1"}})
        })
        .collect();
    let e = handle_op(
        "simulate",
        &json!({"ram_ceiling_mb":1000000000,"actions":actions}),
    )
    .unwrap_err();
    assert!(e.message.contains("total"), "{}", e.message);
}
