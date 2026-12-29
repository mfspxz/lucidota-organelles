use ref_epistemic::handle_op;
use serde_json::json;

fn sha() -> String {
    "a".repeat(64)
}

#[test]
fn certainty_exact_and_caps() {
    let out = handle_op(
        "certainty",
        &json!({"label": "FACT", "confidence_bps": 10000,
                "authority_class": "fs", "rationale": "hashed",
                "evidence_refs": ["sha256:x", "path:/y"],
                "generated_at": "2026-12-29T00:00:00Z"}),
    )
    .unwrap();
    assert_eq!(out["label"], json!("FACT"));
    assert_eq!(out["confidence_bps"], json!(10000));
    assert_eq!(out["authority_class"], json!("fs"));
    assert_eq!(out["rationale"], json!("hashed"));
    assert_eq!(out["evidence_refs"], json!(["sha256:x", "path:/y"]));
    assert_eq!(out["generated_at"], json!("2026-12-29T00:00:00Z"));
    // Caps: rationale 512 chars, at most 32 refs of 256 chars.
    let capped = handle_op(
        "certainty",
        &json!({"label": "POSSIBLE", "confidence_bps": 3500,
                "authority_class": "x", "rationale": "r".repeat(600),
                "evidence_refs": vec!["e".repeat(300); 40]}),
    )
    .unwrap();
    assert_eq!(capped["rationale"].as_str().unwrap().chars().count(), 512);
    let refs = capped["evidence_refs"].as_array().unwrap();
    assert_eq!(refs.len(), 32);
    assert_eq!(refs[0].as_str().unwrap().chars().count(), 256);
    assert_eq!(capped["generated_at"], json!(""));
}

#[test]
fn filesystem_and_parser_exact() {
    let fs = handle_op(
        "filesystem_observation",
        &json!({"sha256": sha(), "path": "/x", "mtime_utc": "2026-01-01"}),
    )
    .unwrap();
    assert_eq!(fs["label"], json!("FACT"));
    assert_eq!(fs["confidence_bps"], json!(10000));
    assert_eq!(
        fs["evidence_refs"],
        json!([format!("sha256:{}", sha()), "path:/x", "mtime:2026-01-01"])
    );
    let clean = handle_op(
        "parser_extraction",
        &json!({"sha256": sha(), "extract_method": "pdf",
                "injection_detected": false}),
    )
    .unwrap();
    assert_eq!(clean["label"], json!("PROBABLE"));
    assert_eq!(clean["confidence_bps"], json!(6500));
    let hostile = handle_op(
        "parser_extraction",
        &json!({"sha256": sha(), "extract_method": "pdf",
                "injection_detected": true}),
    )
    .unwrap();
    assert_eq!(hostile["label"], json!("BULLSHIT"));
    assert_eq!(hostile["confidence_bps"], json!(9000));
    assert_eq!(
        hostile["authority_class"],
        json!("prompt_injection_signature")
    );
}

#[test]
fn preset_flags_exact() {
    let abd = handle_op("abductive_hypothesis", &json!({})).unwrap();
    assert_eq!(abd["label"], json!("POSSIBLE"));
    assert_eq!(abd["confidence_bps"], json!(3500));
    assert_eq!(abd["rationale"], json!("Abductive bridge candidate"));
    let comment = handle_op(
        "comment_prior",
        &json!({"rationale": "operator note", "evidence_refs": ["note:1"]}),
    )
    .unwrap();
    assert_eq!(comment["label"], json!("SURE_MAYBE"));
    assert_eq!(comment["confidence_bps"], json!(2500));
    assert_eq!(comment["rationale"], json!("operator note"));
    assert_eq!(comment["evidence_refs"], json!(["note:1"]));
    let contra = handle_op("contradiction", &json!({})).unwrap();
    assert_eq!(contra["label"], json!("BULLSHIT"));
    assert_eq!(contra["confidence_bps"], json!(8000));
}

#[test]
fn normalize_exact() {
    let out = handle_op(
        "normalize_flag",
        &json!({"value": " fact ", "default": "SURE_MAYBE"}),
    )
    .unwrap();
    assert_eq!(out["label"], json!("FACT"));
    let junk = handle_op(
        "normalize_flag",
        &json!({"value": "junk", "default": "probable"}),
    )
    .unwrap();
    assert_eq!(junk["label"], json!("PROBABLE"));
    let absent = handle_op("normalize_flag", &json!({"default": "POSSIBLE"})).unwrap();
    assert_eq!(absent["label"], json!("POSSIBLE"));
    let bare = handle_op("normalize_flag", &json!({})).unwrap();
    assert_eq!(bare["label"], json!("SURE_MAYBE"));
}

#[test]
fn malformed_certainty_and_refs_rejected() {
    for bad in [
        json!({"label": "fact", "confidence_bps": 5, "authority_class": "x", "rationale": "r"}),
        json!({"label": "FACT", "confidence_bps": 10001, "authority_class": "x", "rationale": "r"}),
        json!({"label": "FACT", "confidence_bps": -1, "authority_class": "x", "rationale": "r"}),
        json!({"label": "FACT", "confidence_bps": "5", "authority_class": "x", "rationale": "r"}),
        json!({"label": "FACT", "confidence_bps": 5, "authority_class": "  ", "rationale": "r"}),
        json!({"label": "FACT", "confidence_bps": 5, "authority_class": "x", "rationale": ""}),
        json!({"label": "FACT", "confidence_bps": 5, "authority_class": "x", "rationale": "r",
               "evidence_refs": "sha256:x"}),
        json!({"label": "FACT", "confidence_bps": 5, "authority_class": "x", "rationale": "r",
               "evidence_refs": [7]}),
        json!({"label": "FACT", "confidence_bps": 5, "authority_class": "x", "rationale": "r",
               "evidence_refs": [null]}),
        json!({"label": "FACT", "confidence_bps": 5, "authority_class": "x", "rationale": "r",
               "evidence_refs": [""]}),
        json!({"label": "FACT", "confidence_bps": 5, "authority_class": "x", "rationale": "r",
               "generated_at": 7}),
    ] {
        assert!(handle_op("certainty", &bad).is_err(), "{bad}");
    }
}

#[test]
fn malformed_presets_and_normalize_rejected() {
    // A non-hex "sha256" must not mint a FACT/10000 custody claim.
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256": "xyz", "path": "/x"})
    )
    .is_err());
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256": sha(), "path": "  "})
    )
    .is_err());
    assert!(handle_op(
        "filesystem_observation",
        &json!({"sha256": sha(), "path": "/x", "mtime_utc": 7})
    )
    .is_err());
    // Mistyped injection flag must not downgrade BULLSHIT to PROBABLE.
    assert!(handle_op(
        "parser_extraction",
        &json!({"sha256": sha(), "extract_method": "pdf",
                "injection_detected": "true"})
    )
    .is_err());
    assert!(handle_op(
        "parser_extraction",
        &json!({"sha256": "", "extract_method": "pdf"})
    )
    .is_err());
    assert!(handle_op(
        "parser_extraction",
        &json!({"sha256": sha(), "extract_method": " "})
    )
    .is_err());
    assert!(handle_op("abductive_hypothesis", &json!({"rationale": 7})).is_err());
    assert!(handle_op("comment_prior", &json!({"evidence_refs": [7]})).is_err());
    assert!(handle_op("contradiction", &json!({"rationale": ""})).is_err());
    // Invalid default must not leak through as a label.
    assert!(handle_op(
        "normalize_flag",
        &json!({"value": "junk", "default": "banana"})
    )
    .is_err());
    assert!(handle_op("normalize_flag", &json!({"value": 7})).is_err());
    assert!(handle_op("normalize_flag", &json!({"default": 7})).is_err());
}
