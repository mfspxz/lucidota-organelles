use ref_lens_audit::{handle_op, manifest};
use serde_json::json;

fn run_bin(args: &[&str], input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-lens-audit"))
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

fn cand() -> serde_json::Value {
    json!({"candidate_key":"plain","display_name":"Plain","family":"fam",
        "classification":"usable_now","fast_path_compatible":true,
        "benchmark_required":false,"license_id":"mit","source_uri":"u","notes":""})
}
#[test]
fn valid_semantics_preserved_wave109() {
    let v = handle_op("enforce", &json!({"candidate":cand()})).unwrap();
    assert_eq!(v["findings"], json!([]));
    let v = handle_op(
        "report",
        &json!({"manifest":{"vendors":[cand()]},"root":"/r","created_at":"t0"}),
    )
    .unwrap();
    assert_eq!(v["summary"]["usable_now"], json!(1));
    assert_eq!(v["candidates"][0]["license_id"], json!("mit"));
}
#[test]
fn manifest_file_and_schema_bounds_current_wave109() {
    manifest_file_current("lens-audit.v1.json");
    let c = manifest().contracts;
    let candidate = &c[0].input_schema["properties"]["candidate"];
    assert_eq!(candidate["additionalProperties"], json!(false));
    assert_eq!(
        candidate["properties"]["candidate_key"]["minLength"],
        json!(1)
    );
    assert_eq!(
        candidate["properties"]["classification"]["enum"]
            .as_array()
            .unwrap()
            .len(),
        5
    );
    assert_eq!(
        candidate["properties"]["notes"]["maxLength"],
        json!(1000000)
    );
    assert_eq!(
        candidate["properties"]["fast_path_compatible"]["type"],
        json!("boolean")
    );
    let vendors = &c[1].input_schema["properties"]["manifest"]["properties"]["vendors"];
    assert_eq!(vendors["maxItems"], json!(100000));
    assert_eq!(vendors["items"]["additionalProperties"], json!(false));
    assert_eq!(
        c[2].input_schema["properties"]["local_hits"]["maxItems"],
        json!(100000)
    );
}
#[test]
fn binary_surface_bounded_wave109() {
    binary_bundle(br#"{"op":"enforce","input":{"candidate":{"candidate_key":"k","classification":"usable_now"}}}"#, "enforce");
}
#[test]
fn identity_lookalikes_and_blank_fields_wave109() {
    for (k, v) in [
        ("candidate_key", "plain\u{202e}"),
        ("family", "fam\u{200b}"),
        ("display_name", "Plain\u{2060}"),
        ("license_id", "mit\u{feff}"),
        ("source_uri", "u\u{202a}"),
        ("family", " fam"),
        ("display_name", ""),
        ("license_id", ""),
        ("source_uri", " "),
    ] {
        let mut c = cand();
        c[k] = json!(v);
        assert!(
            handle_op("enforce", &json!({"candidate":c})).is_err(),
            "{k}={v:?}"
        );
    }
    let m = json!({"vendors":[cand()]});
    assert!(handle_op("report", &json!({"manifest":m,"created_at":"t\u{200b}"})).is_err());
    assert!(handle_op(
        "report",
        &json!({"manifest":{"vendors":[cand()]},"root":"/r\u{202e}"})
    )
    .is_err());
}
#[test]
fn rule_evasion_and_evidence_wave109() {
    // LoRA/PEFT scan covered key+family only: display_name evaded it.
    let mut c = cand();
    c["display_name"] = json!("PEFT adapter");
    let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
    assert_eq!(v["findings"].as_array().unwrap().len(), 1);
    assert!(v["findings"][0]
        .as_str()
        .unwrap()
        .starts_with("STANDARD_LORA"));
    // FP spellings fp-16/float16 evaded the fp16 substring scan.
    for notes in ["fp-16 adapter", "float16 adapter", "FP-32 adapter"] {
        let mut c = cand();
        c["notes"] = json!(notes);
        let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
        assert!(
            v["findings"][0].as_str().unwrap().starts_with("FP_HOTPATH"),
            "{notes}"
        );
    }
    // The FP finding says "without benchmark evidence" but fired even with
    // substantive evidence present.
    let mut c = cand();
    c["notes"] = json!("fp16 adapter");
    c["benchmark_evidence"] = json!("bench: 12ms");
    let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
    assert_eq!(v["findings"], json!([]));
}
#[test]
fn aggregate_budget_and_notes_chars_wave109() {
    // Notes cap stated in chars, measured in bytes.
    let mut c = cand();
    c["notes"] = json!("é".repeat(600_000));
    assert!(handle_op("enforce", &json!({"candidate":c})).is_ok());
    // No aggregate budget across vendors: 20 x 600k-char notes cloned into
    // the report (12M chars) although each candidate is within its cap.
    let vendors: Vec<serde_json::Value> = (0..20)
        .map(|i| {
            let mut c = cand();
            c["candidate_key"] = json!(format!("k{i}"));
            c["notes"] = json!("x".repeat(600_000));
            c
        })
        .collect();
    assert!(handle_op(
        "validate_manifest",
        &json!({"manifest":{"vendors":vendors}})
    )
    .is_err());
    // fast_path_contract budget was checked in report but not validate.
    let contract = "x".repeat(2_000_000);
    assert!(handle_op(
        "validate_manifest",
        &json!({"manifest":{"vendors":[],"fast_path_contract":contract}})
    )
    .is_err());
}
