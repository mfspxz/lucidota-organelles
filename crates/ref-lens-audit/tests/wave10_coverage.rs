use ref_lens_audit::handle_op;
use serde_json::json;
fn cand(key: &str, class: &str, fast: bool) -> serde_json::Value {
    json!({"candidate_key":key,"display_name":key,"family":"fam",
        "classification":class,"fast_path_compatible":fast,
        "benchmark_required":false,"license_id":"mit","source_uri":"u","notes":""})
}
#[test]
fn enforce_clean_exact() {
    let v = handle_op(
        "enforce",
        &json!({"candidate": cand("plain", "usable_now", true)}),
    )
    .unwrap();
    assert_eq!(v["findings"], json!([]));
    let v = handle_op(
        "enforce",
        &json!({"candidate": cand("standard-lora", "unsafe_for_fastpath", false)}),
    )
    .unwrap();
    assert_eq!(v["findings"], json!([]));
}
#[test]
fn enforce_lora_violation_exact() {
    let v = handle_op(
        "enforce",
        &json!({"candidate": cand("Standard LoRA adapter", "usable_now", false)}),
    )
    .unwrap();
    assert_eq!(v["findings"].as_array().unwrap().len(), 1);
    assert!(v["findings"][0]
        .as_str()
        .unwrap()
        .starts_with("STANDARD_LORA_RULE_VIOLATION"));
    let v = handle_op(
        "enforce",
        &json!({"candidate": cand("peft-thing", "unsafe_for_fastpath", true)}),
    )
    .unwrap();
    assert_eq!(v["findings"].as_array().unwrap().len(), 1);
}
#[test]
fn enforce_fp_and_benchmark_exact() {
    let mut c = cand("plain", "usable_now", true);
    c["notes"] = json!("FP16 adapter");
    let v = handle_op("enforce", &json!({"candidate": c})).unwrap();
    assert!(v["findings"][0]
        .as_str()
        .unwrap()
        .starts_with("FP_HOTPATH_CONFLICT"));
    let mut c = cand("plain", "usable_now", true);
    c["benchmark_required"] = json!(true);
    let v = handle_op("enforce", &json!({"candidate": c.clone()})).unwrap();
    assert_eq!(
        v["findings"],
        json!(["FAST_PATH_CLAIM_NEEDS_BENCHMARK_EVIDENCE"])
    );
    c["benchmark_evidence"] = json!("bench-1");
    let v = handle_op("enforce", &json!({"candidate": c})).unwrap();
    assert_eq!(v["findings"], json!([]));
}
#[test]
fn validate_manifest_exact() {
    let m = json!({"vendors":[cand("a","usable_now",false), cand("b","unsupported",false)]});
    let v = handle_op("validate_manifest", &json!({"manifest": m})).unwrap();
    assert_eq!(v, json!({"valid":true,"vendors":2}));
    let m = json!({"vendors":[cand("a","bogus",false)]});
    assert!(handle_op("validate_manifest", &json!({"manifest": m})).is_err());
}
#[test]
fn report_exact() {
    let m = json!({"fast_path_contract":"c1","vendors":[
        cand("a","usable_now",false), cand("standard-lora","usable_now",false),
        cand("b","unsupported",false)]});
    let v = handle_op(
        "report",
        &json!({"manifest":m,"local_hits":["h1"],
        "root":"/r","created_at":"t0"}),
    )
    .unwrap();
    assert_eq!(v["summary"]["usable_now"], json!(2));
    assert_eq!(v["summary"]["unsupported"], json!(1));
    assert_eq!(v["summary"]["research_only"], json!(0));
    assert_eq!(v["hard_rule_violations"].as_array().unwrap().len(), 1);
    assert_eq!(
        v["hard_rule_violations"][0]["candidate_key"],
        json!("standard-lora")
    );
    assert_eq!(v["local_reference_scan"]["hit_count"], json!(1));
    assert_eq!(v["candidates"][0]["license_id"], json!("mit"));
}
#[test]
fn defect_malformed_rejected_not_silent_default() {
    // missing/non-object candidate enforced as clean
    assert!(handle_op("enforce", &json!({})).is_err());
    assert!(handle_op("enforce", &json!({"candidate":"x"})).is_err());
    // wrong-typed fields evaded rules via unwrap_or defaults
    let mut c = cand("standard-lora", "unsafe_for_fastpath", false);
    c["fast_path_compatible"] = json!("yes");
    assert!(handle_op("enforce", &json!({"candidate": c})).is_err());
    let mut c = cand("plain", "usable_now", true);
    c["benchmark_required"] = json!(true);
    c["benchmark_evidence"] = json!({});
    let v = handle_op("enforce", &json!({"candidate": c})).unwrap();
    assert_eq!(
        v["findings"],
        json!(["FAST_PATH_CLAIM_NEEDS_BENCHMARK_EVIDENCE"])
    );
    // missing manifest / non-array vendors validated as empty-valid
    assert!(handle_op("validate_manifest", &json!({})).is_err());
    assert!(handle_op("validate_manifest", &json!({"manifest":{"vendors":"x"}})).is_err());
    assert!(handle_op(
        "report",
        &json!({"manifest":{"vendors":[]},"local_hits":"x"})
    )
    .is_err());
}
