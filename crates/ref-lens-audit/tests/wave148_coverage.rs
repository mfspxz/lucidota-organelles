//! Wave148 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_lens_audit::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-lens-audit"))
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
fn shape_named(op: &str) {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op(op, &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}
fn manifest_readonly() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn echo_masked() {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&bad, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
}
fn schema_needles(needles: &[&str]) {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn cli_dup(op: &str, input: &str) {
    let p = [
        "{\"op\":\"",
        op,
        "\",\"\\u006fp\":\"",
        op,
        "\",\"input\":",
        input,
        "}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn cand() -> serde_json::Value {
    json!({"candidate_key":"plain","display_name":"Plain","family":"fam",
        "classification":"usable_now","fast_path_compatible":true,
        "benchmark_required":false,"license_id":"mit","source_uri":"u","notes":""})
}

#[test]
fn valid_semantics_preserved_wave148() {
    let v = handle_op("enforce", &json!({"candidate":cand()})).unwrap();
    assert_eq!(v["findings"], json!([]));
    let mut c = cand();
    c["candidate_key"] = json!("peft-thing");
    c["classification"] = json!("unsafe_for_fastpath");
    let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
    assert_eq!(v["findings"].as_array().unwrap().len(), 1);
    assert!(v["findings"][0]
        .as_str()
        .unwrap()
        .starts_with("STANDARD_LORA"));
    let v = handle_op(
        "validate_manifest",
        &json!({"manifest":{"vendors":[cand()]}}),
    )
    .unwrap();
    assert_eq!(v, json!({"valid":true,"vendors":1}));
    let v = handle_op(
        "report",
        &json!({"manifest":{"vendors":[cand()]},"root":"/r","created_at":"t0"}),
    )
    .unwrap();
    assert_eq!(v["summary"]["usable_now"], json!(1));
    assert_eq!(v["candidates"][0]["license_id"], json!("mit"));
    assert_eq!(v["local_reference_scan"]["hit_count"], json!(0));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg("enforce", &json!({"candidate":cand(),"bogus\u{e0100}":1}));
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    for bad in ["a\u{e0100}", "a\u{3164}\u{2800}", "a\u{034f}", "a\u{fe0f}"] {
        for key in [
            "candidate_key",
            "family",
            "display_name",
            "license_id",
            "source_uri",
        ] {
            let mut c = cand();
            c[key] = json!(bad);
            assert!(
                handle_op("enforce", &json!({"candidate":c})).is_err(),
                "{key} {bad:?}"
            );
        }
        for key in ["root", "created_at"] {
            let mut input = json!({"manifest":{"vendors":[cand()]}});
            input[key] = json!(bad);
            assert!(handle_op("report", &input).is_err(), "{key} {bad:?}");
        }
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("enforce", &json!({})), "candidate", "missing");
    has(
        &msg("enforce", &json!({"candidate":null})),
        "candidate",
        "null",
    );
    has(
        &msg("enforce", &json!({"candidate":"x"})),
        "candidate",
        "string",
    );
    has(
        &msg("enforce", &json!({"candidate":{}})),
        "candidate_key",
        "missing",
    );
    let mut c = cand();
    c["candidate_key"] = json!(null);
    has(
        &msg("enforce", &json!({"candidate":c})),
        "candidate_key",
        "null",
    );
    let mut c = cand();
    c.as_object_mut().unwrap().remove("classification");
    has(
        &msg("enforce", &json!({"candidate":c})),
        "classification",
        "missing",
    );
    let mut c = cand();
    c["classification"] = json!(null);
    has(
        &msg("enforce", &json!({"candidate":c})),
        "classification",
        "null",
    );
    let mut c = cand();
    c["classification"] = json!(5);
    has(
        &msg("enforce", &json!({"candidate":c})),
        "classification",
        "number",
    );
    for (key, val, word) in [
        ("family", json!(null), "null"),
        ("notes", json!(null), "null"),
        ("fast_path_compatible", json!(null), "null"),
        ("benchmark_required", json!("yes"), "string"),
        ("benchmark_evidence", json!(5), "number"),
    ] {
        let mut c = cand();
        c[key] = val;
        has(&msg("enforce", &json!({"candidate":c})), key, word);
    }
    has(&msg("validate_manifest", &json!({})), "manifest", "missing");
    has(
        &msg("validate_manifest", &json!({"manifest":null})),
        "manifest",
        "null",
    );
    has(
        &msg("validate_manifest", &json!({"manifest":{}})),
        "vendors",
        "missing",
    );
    has(
        &msg("validate_manifest", &json!({"manifest":{"vendors":null}})),
        "vendors",
        "null",
    );
    has(
        &msg("validate_manifest", &json!({"manifest":{"vendors":"x"}})),
        "vendors",
        "string",
    );
    has(
        &msg("validate_manifest", &json!({"manifest":{"vendors":[null]}})),
        "vendors[0]",
        "null",
    );
    let man = json!({"vendors":[cand()]});
    has(
        &msg("report", &json!({"manifest":man,"local_hits":null})),
        "local_hits",
        "null",
    );
    has(
        &msg("report", &json!({"manifest":{"vendors":[]},"root":null})),
        "root",
        "null",
    );
    has(
        &msg("report", &json!({"manifest":{"vendors":[]},"created_at":5})),
        "created_at",
        "number",
    );
}
#[test]
fn non_object_and_core_rule_scan_evasions() {
    shape_named("enforce");
    shape_named("validate_manifest");
    shape_named("report");
    // Core: LoRA scan ignored notes, so a candidate described only in
    // notes as standard LoRA / QLoRA evaded the hard rule entirely.
    for notes in ["standard LoRA adapter", "QLoRA build"] {
        let mut c = cand();
        c["notes"] = json!(notes);
        c["fast_path_compatible"] = json!(false);
        let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
        assert!(
            v["findings"][0]
                .as_str()
                .unwrap()
                .starts_with("STANDARD_LORA"),
            "{notes}: {v}"
        );
    }
    // Core: FP scan covered notes only and missed fp_16/float_32
    // spellings, so the same adapter evaded via display_name/spelling.
    let mut c = cand();
    c["display_name"] = json!("fp_16 adapter");
    let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
    assert!(
        v["findings"][0].as_str().unwrap().starts_with("FP_HOTPATH"),
        "{v}"
    );
    let mut c = cand();
    c["notes"] = json!("float_32 adapter");
    let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
    assert!(
        v["findings"][0].as_str().unwrap().starts_with("FP_HOTPATH"),
        "{v}"
    );
    // Core: STANDARD_LORA finding text says "unless benchmark proves
    // hot-path safety" but fired even with substantive evidence.
    let mut c = cand();
    c["candidate_key"] = json!("peft-thing");
    c["classification"] = json!("unsafe_for_fastpath");
    c["benchmark_evidence"] = json!("bench: 12ms");
    let v = handle_op("enforce", &json!({"candidate":c})).unwrap();
    assert_eq!(v["findings"], json!([]), "{v}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "duplicate candidate_key rejected",
        "vendors aggregate budget",
        "extended invisible identity rejected",
        "substantive benchmark evidence suppresses",
        "rule scan covers notes",
        "local_hits capped at 100000",
    ]);
    let path = format!(
        "{}/manifests/lens-audit.v1.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let on_disk: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(
        on_disk,
        serde_json::to_value(manifest()).unwrap(),
        "manifest file stale"
    );
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup(
        "enforce",
        "{\"candidate\":{\"candidate_key\":\"k\",\"classification\":\"usable_now\"}}",
    );
    let (ok, _o, err) = run_bin(
        br#"{"op":"enforce","input":{"candidate":{"candidate_key":"a","candidate_key":"b","classification":"usable_now"}}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
}
