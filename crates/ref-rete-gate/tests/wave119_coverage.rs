use ref_rete_gate::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-rete-gate"))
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
fn schema(op: &str, prop: &str) -> serde_json::Value {
    manifest()
        .contracts
        .iter()
        .find(|c| c.op == op)
        .unwrap()
        .input_schema["properties"][prop]
        .clone()
}

#[test]
fn valid_semantics_preserved_wave119() {
    let r = handle_op(
        "plan",
        &json!({"pool": ["minhash", "lora_preemption"],
        "selected_algorithm": "lora_preemption", "packet": {"text_surface": "x"}}),
    )
    .unwrap();
    assert_eq!(r["selected_engine"], "gpu_q4_deepseek");
    let r = handle_op(
        "reward",
        &json!({"packet": {}, "result": {"fact_markers": 2},
        "runtime_ms": 250.0, "algorithm": "minhash"}),
    )
    .unwrap();
    assert_eq!(r["facts"], 2);
    let r = handle_op(
        "execute",
        &json!({"algorithm": "treelite_date_router",
        "packet": {"text_surface": "on 2024-02-29 and Mar 5, 2026"}}),
    )
    .unwrap();
    assert_eq!(r["date_count"], 2);
}

#[test]
fn manifest_file_and_schema_bounds_wave119() {
    let path = format!("{}/manifests/rete-gate.v1.json", env!("CARGO_MANIFEST_DIR"));
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
    assert_eq!(
        schema("prune", "existing_paths")["items"]["type"],
        json!("string")
    );
    assert_eq!(
        schema("prune", "existing_paths")["items"]["maxLength"],
        json!(4096)
    );
    assert_eq!(schema("plan", "pool")["minItems"], json!(1));
    assert_eq!(schema("plan", "pool")["items"]["type"], json!("string"));
    assert_eq!(schema("reward", "runtime_ms")["minimum"], json!(0));
    assert_eq!(
        schema("bandit_update", "decision")["additionalProperties"],
        json!(false)
    );
    assert_eq!(
        schema("bandit_update", "decision")["required"],
        json!([
            "context_id",
            "selected_algorithm",
            "reward",
            "algorithm_pool"
        ])
    );
}

#[test]
fn binary_surface_bounded_wave119() {
    let valid = br#"{"op":"stable_hash","input":{"obj":{"a":1}}}"#;
    let mut big = vec![b' '; 17 * 1024 * 1024];
    big.extend_from_slice(valid);
    let (ok, _o, err) = run_bin(&[], &big);
    assert!(!ok && err.contains("stdin"), "unbounded stdin accepted");
    let (ok, _o, err) = run_bin(&[], br#"{"op":42,"input":{}}"#);
    assert!(!ok && err.contains("envelope"), "mistyped op: {err}");
    let (ok, _o, err) = run_bin(&[], br#"{"op":"stable_hash"}"#);
    assert!(!ok && err.contains("envelope"), "missing input: {err}");
    let mut extra = valid.to_vec();
    extra.pop();
    extra.extend_from_slice(br#","evil":1}"#);
    assert!(!run_bin(&[], &extra).0, "extra envelope field accepted");
    assert!(!run_bin(&["--bogus"], valid).0, "unknown CLI arg ignored");
    assert!(
        !run_bin(&["--manifest", "extra"], b"").0,
        "--manifest extra accepted"
    );
    let (ok, out, _e) = run_bin(&["--manifest"], b"");
    assert!(ok && out.contains("\"name\""), "{out}");
    assert!(run_bin(&[], valid).0, "valid envelope refused");
}

#[test]
fn identity_invisibles_rejected_wave119() {
    for bad in ["a\u{202e}b", "a\u{200b}b", "a\u{feff}b"] {
        assert!(
            handle_op(
                "bandit_update",
                &json!({"decision": {"context_id": bad,
            "selected_algorithm": "minhash", "reward": 1.0,
            "algorithm_pool": ["minhash"]}})
            )
            .is_err(),
            "context_id {bad:?} accepted"
        );
        assert!(
            handle_op(
                "prune",
                &json!({"packet": {},
            "existing_paths": [bad]})
            )
            .is_err(),
            "existing_path {bad:?} accepted"
        );
        assert!(
            handle_op("prune", &json!({"packet": {"source_path": bad}})).is_err(),
            "source_path {bad:?} accepted"
        );
    }
}

#[test]
fn selected_must_be_in_pool_wave119() {
    assert!(
        handle_op(
            "plan",
            &json!({"pool": ["minhash"],
        "selected_algorithm": "lora_preemption", "packet": {}})
        )
        .is_err(),
        "plan selected outside pool accepted"
    );
    assert!(
        handle_op(
            "bandit_update",
            &json!({"decision": {"context_id": "c",
        "selected_algorithm": "ternary_router", "reward": 1.0,
        "algorithm_pool": ["minhash"]}})
        )
        .is_err(),
        "bandit selected outside pool accepted"
    );
}

#[test]
fn explicit_zero_vram_and_real_dates_wave119() {
    // Explicit vram_penalty 0 must not fall back to the registry penalty
    // (lora_preemption registry vram = 0.35, engine penalty 0.04).
    let r = handle_op(
        "reward",
        &json!({"packet": {},
        "result": {"fact_markers": 1, "vram_penalty": 0.0},
        "runtime_ms": 0, "algorithm": "lora_preemption"}),
    )
    .unwrap();
    assert_eq!(r["reward"], json!(0.96), "{r}");
    assert_eq!(r["penalty_reason"], json!(null));
    // Impossible calendar dates are not dates.
    let r = handle_op(
        "execute",
        &json!({"algorithm": "treelite_date_router",
        "packet": {"text_surface": "2026-02-31 2023-02-29 Feb 30, 2026 Apr 31, 2026"}}),
    )
    .unwrap();
    assert_eq!(r["date_count"], 0, "{r}");
    assert_eq!(r["fact_markers"], 0);
}
