use ref_compute_router::{handle_op, manifest};
use serde_json::json;
fn rank(extra: serde_json::Value) -> serde_json::Value {
    json!({"task":{"task_class":"inference","extra":extra},
     "feasible":[{"key":"nvidia/a","has_evidence":true,"quality":0.9},
                 {"key":"local/lucidota-agent","has_evidence":true,"quality":0.5}]})
}
#[test]
fn valid_semantics_preserved_wave118() {
    let r = handle_op("rank", &rank(json!({"value":0.9}))).unwrap();
    assert_eq!(r["chosen_source"], json!("nvidia/a"));
    let r = handle_op("rank", &rank(json!({"value":0.1}))).unwrap();
    assert_eq!(r["chosen_source"], json!("local/lucidota-agent"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave118() {
    manifest_file_current("compute-router.v1.json");
    assert_eq!(schema(0, "extra")["additionalProperties"], json!(false));
    assert_eq!(
        schema(0, "extra")["properties"]["priority"]["enum"],
        json!(["P0", "P1", "P2", "P3", "P4", "P5"])
    );
    assert_eq!(
        schema(0, "extra")["properties"]["second_opinion"]["type"],
        json!("boolean")
    );
    assert_eq!(schema(2, "task")["additionalProperties"], json!(false));
    assert_eq!(
        schema(2, "task")["properties"]["security_class"]["enum"],
        json!(["low", "medium", "high", "critical"])
    );
    assert_eq!(
        schema(2, "task")["properties"]["input_size"]["minimum"],
        json!(0)
    );
    assert_eq!(schema(2, "nvidia_feasible")["default"], json!(false));
    assert_eq!(schema(3, "feasible")["items"]["type"], json!("string"));
    assert_eq!(
        schema(4, "feasible")["items"]["additionalProperties"],
        json!(false)
    );
    assert_eq!(schema(4, "feasible")["items"]["required"], json!(["key"]));
    assert_eq!(
        schema(4, "feasible")["items"]["properties"]["quality"]["maximum"],
        json!(1)
    );
    assert_eq!(
        schema(4, "infeasible")["additionalProperties"]["type"],
        json!("string")
    );
    assert_eq!(schema(4, "quota")["additionalProperties"], json!(false));
    assert_eq!(
        schema(4, "quota")["properties"]["utilization"]["minimum"],
        json!(0)
    );
    assert_eq!(schema(4, "campaign_valid")["default"], json!(false));
}
#[test]
fn binary_surface_bounded_wave118() {
    binary_bundle(
        br#"{"op":"task_value","input":{"extra":{"value":0.5}}}"#,
        "task_value",
    );
}
#[test]
fn identity_invisibles_rejected_wave118() {
    for bad in ["nvidia/a\u{202e}", "local/b\u{200b}", "camp\u{feff}1"] {
        let mut i = rank(json!({"value":0.9}));
        i["feasible"][0]["key"] = json!(bad);
        assert!(
            handle_op("rank", &i).is_err(),
            "feasible key {bad:?} accepted"
        );
        let r = handle_op("priority", &json!({"extra":{"value":0.5,"campaign":bad}}));
        assert!(r.is_err(), "campaign {bad:?} accepted");
    }
}
#[test]
fn campaign_valid_without_campaign_keeps_reserve_wave118() {
    // campaign_valid=true with no campaign named bypassed the scarce
    // trivia gate and spent the reserved nvidia source on value 0.1.
    let mut i = rank(json!({"value":0.1}));
    i["campaign_valid"] = json!(true);
    let r = handle_op("rank", &i).unwrap();
    assert_eq!(r["chosen_source"], json!("local/lucidota-agent"), "{r}");
    assert!(
        r["infeasible"]["nvidia/a"]
            .as_str()
            .unwrap()
            .contains("STRATEGIC_RESOURCE_RESERVED"),
        "{r}"
    );
    // A named, valid campaign still opens the gate.
    let mut i = rank(json!({"value":0.1,"campaign":"camp1"}));
    i["campaign_valid"] = json!(true);
    let r = handle_op("rank", &i).unwrap();
    assert_eq!(r["chosen_source"], json!("nvidia/a"), "{r}");
}
#[test]
fn compat_prefix_boundary_wave118() {
    // "local/lucidota-agent" prefix-matched an unrelated
    // "local/lucidota-agent-evil"; "nvidia/" matched with empty suffix.
    let r = handle_op(
        "compat",
        &json!({"task_class":"inference",
        "feasible":["local/lucidota-agent-evil","local/lucidota-agent","nvidia/","nvidia/a"]}),
    )
    .unwrap();
    assert_eq!(
        r["feasible"],
        json!(["local/lucidota-agent", "nvidia/a"]),
        "{r}"
    );
}

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-compute-router"))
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
