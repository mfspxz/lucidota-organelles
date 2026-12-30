use ref_lens_audit::handle_op;
use serde_json::json;
fn cand(key: &str) -> serde_json::Value {
    json!({"candidate_key":key,"display_name":key,"family":"fam",
        "classification":"usable_now","fast_path_compatible":false,
        "benchmark_required":false,"license_id":"mit","source_uri":"u","notes":""})
}
#[test]
fn valid_semantics_preserved() {
    // absent optional candidate fields keep defaults in report
    let m = json!({"vendors":[{"candidate_key":"a","classification":"usable_now"}]});
    let v = handle_op("report", &json!({"manifest":m})).unwrap();
    assert_eq!(v["candidates"][0]["license_id"], json!("unknown"));
    assert_eq!(v["candidates"][0]["fast_path_compatible"], json!(false));
    assert_eq!(v["created_at"], json!(""));
    assert_eq!(v["local_reference_scan"]["hit_count"], json!(0));
    // fast_path_contract passthrough preserved
    let m = json!({"fast_path_contract":{"x":1},"vendors":[]});
    let v = handle_op("report", &json!({"manifest":m})).unwrap();
    assert_eq!(v["fast_path_contract"], json!({"x":1}));
}
#[test]
fn unknown_fields_rejected() {
    let mut c = cand("a");
    c["fast_path_compatibl"] = json!(true);
    assert!(handle_op("enforce", &json!({"candidate":c})).is_err());
    assert!(handle_op("enforce", &json!({"candidate":cand("a"),"manifest":{}})).is_err());
    assert!(handle_op(
        "validate_manifest",
        &json!({"manifest":{"vendors":[],"vendorz":[]}})
    )
    .is_err());
    assert!(handle_op(
        "report",
        &json!({"manifest":{"vendors":[]},"local_hitz":[]})
    )
    .is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("enforce", &json!([1])).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let vendors: Vec<_> = (0..100_001)
        .map(|i| json!({"candidate_key":format!("k{i}"),"classification":"usable_now"}))
        .collect();
    assert!(handle_op(
        "validate_manifest",
        &json!({"manifest":{"vendors":vendors}})
    )
    .is_err());
    let hits: Vec<_> = (0..100_001).map(|i| json!(i)).collect();
    assert!(handle_op(
        "report",
        &json!({"manifest":{"vendors":[]},"local_hits":hits})
    )
    .is_err());
    let mut c = cand("a");
    c["notes"] = json!("x".repeat(1_000_001));
    assert!(handle_op("enforce", &json!({"candidate":c})).is_err());
}
#[test]
fn identity_and_classification_validated_in_enforce() {
    // bogus classification was clean in enforce (only vendors() checked it)
    let mut c = cand("a");
    c["classification"] = json!("bogus");
    assert!(handle_op("enforce", &json!({"candidate":c})).is_err());
    // missing/blank/padded candidate_key was clean
    let mut c = cand("a");
    c.as_object_mut().unwrap().remove("candidate_key");
    assert!(handle_op("enforce", &json!({"candidate":c})).is_err());
    assert!(handle_op("enforce", &json!({"candidate":cand(" a ")})).is_err());
    assert!(handle_op("enforce", &json!({"candidate":cand("  ")})).is_err());
    // duplicate candidate keys in one manifest silently double-counted
    let m = json!({"vendors":[cand("a"),cand("a")]});
    assert!(handle_op("validate_manifest", &json!({"manifest":m})).is_err());
}
#[test]
fn benchmark_evidence_mistyped_or_blank_not_evidence() {
    let mut c = cand("a");
    c["fast_path_compatible"] = json!(true);
    c["benchmark_required"] = json!(true);
    // whitespace-only string counted as evidence
    c["benchmark_evidence"] = json!("   ");
    let v = handle_op("enforce", &json!({"candidate":c.clone()})).unwrap();
    assert_eq!(
        v["findings"],
        json!(["FAST_PATH_CLAIM_NEEDS_BENCHMARK_EVIDENCE"])
    );
    // bool/number evidence silently counted as present
    c["benchmark_evidence"] = json!(true);
    assert!(handle_op("enforce", &json!({"candidate":c.clone()})).is_err());
    c["benchmark_evidence"] = json!(5);
    assert!(handle_op("enforce", &json!({"candidate":c})).is_err());
}
