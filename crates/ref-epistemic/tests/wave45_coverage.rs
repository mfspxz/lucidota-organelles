use ref_epistemic::handle_op;
use serde_json::json;
fn sha() -> String {
    "a".repeat(64)
}
#[test]
fn valid_semantics_preserved() {
    // absent rationale/refs/generated_at defaults preserved
    let o = handle_op("abductive_hypothesis", &json!({})).unwrap();
    assert_eq!(o["label"], json!("POSSIBLE"));
    assert_eq!(o["generated_at"], json!(""));
    // normalize_flag trims/case-folds by design
    let o = handle_op("normalize_flag", &json!({"value":" fact "})).unwrap();
    assert_eq!(o["label"], json!("FACT"));
    let o = handle_op("normalize_flag", &json!({"value":"bogus"})).unwrap();
    assert_eq!(o["label"], json!("SURE_MAYBE"));
}
#[test]
fn unknown_fields_rejected() {
    assert!(handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1,"authority_class":"fs","rationale":"r","zz":1})
    )
    .is_err());
    // typo'd injection flag silently treated as clean extraction
    assert!(handle_op(
        "parser_extraction",
        &json!({"sha256":sha(),"extract_method":"pdf","injection_detecte":true})
    )
    .is_err());
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256":sha(),"path":"/x","mtime":1})
    )
    .is_err());
    assert!(handle_op("normalize_flag", &json!({"value":"FACT","defaut":"FACT"})).is_err());
}
#[test]
fn unknown_op_not_found_and_non_object_rejected() {
    let e = handle_op("nope", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
    assert!(handle_op("contradiction", &json!([])).is_err());
    assert!(handle_op("comment_prior", &json!("x")).is_err());
}
#[test]
fn unbounded_inputs_capped() {
    // refs validated entry-by-entry then truncated to 32: unbounded work
    let refs: Vec<String> = (0..100_001).map(|i| format!("r{i}")).collect();
    assert!(handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1,"authority_class":"fs","rationale":"r","evidence_refs":refs})
    )
    .is_err());
    let huge = "r".repeat(1_000_001);
    assert!(handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1,"authority_class":"fs","rationale":huge})
    )
    .is_err());
}
#[test]
fn padded_identities_rejected() {
    assert!(handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1,"authority_class":" fs ","rationale":"r"})
    )
    .is_err());
    assert!(handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1,"authority_class":"fs","rationale":"r","evidence_refs":[" sha256:x"]})
    )
    .is_err());
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256":sha(),"path":" /x "})
    )
    .is_err());
    // blank/padded generated_at echoed verbatim before
    assert!(handle_op("contradiction", &json!({"generated_at":"  "})).is_err());
    assert!(handle_op("contradiction", &json!({"generated_at":" 2026-01-01 "})).is_err());
}
#[test]
fn mistyped_fields_rejected() {
    assert!(handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1,"authority_class":"fs","rationale":"r","generated_at":7})
    )
    .is_err());
    // padded extract_method echoed into evidence ref before
    assert!(handle_op(
        "parser_extraction",
        &json!({"sha256":sha(),"extract_method":" pdf "})
    )
    .is_err());
    assert!(handle_op(
        "parser_extraction",
        &json!({"sha256":sha(),"extract_method":"pdf","injection_detected":"yes"})
    )
    .is_err());
    assert!(handle_op(
        "certainty",
        &json!({"label":"FACT","confidence_bps":1.5,"authority_class":"fs","rationale":"r"})
    )
    .is_err());
}
