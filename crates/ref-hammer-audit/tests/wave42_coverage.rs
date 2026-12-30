use ref_hammer_audit::handle_op;
use serde_json::json;

#[test]
fn unknown_fields_and_op_rejected() {
    // Typo'd max_chars silently fell back to the 6000 default.
    assert!(handle_op(
        "prompt",
        &json!({"path": "scripts/a.py", "content": "x", "max_char": 3})
    )
    .is_err());
    assert!(handle_op("parse_response", &json!({"text": "{}", "path": "x"})).is_err());
    assert!(handle_op(
        "receipt",
        &json!({"ts": "t", "findings": [], "max_files": 1})
    )
    .is_err());
    assert!(handle_op(
        "recent_filter",
        &json!({"changed": [], "existing": [], "max_file": 1})
    )
    .is_err());
    assert!(handle_op("prompt", &json!([])).is_err());
    assert!(handle_op("receipt", &json!("x")).is_err());
    let e = handle_op("bogus", &json!({})).unwrap_err();
    assert_eq!(e.code, "not_found");
}

#[test]
fn prompt_path_identity_and_caps() {
    assert!(handle_op("prompt", &json!({"path": " scripts/a.py", "content": "x"})).is_err());
    assert!(handle_op("prompt", &json!({"path": " ", "content": "x"})).is_err());
    assert!(handle_op(
        "prompt",
        &json!({"path": "scripts/a.py", "content": "x", "max_chars": 1_000_001})
    )
    .is_err());
    let huge = "a".repeat(1_000_001);
    assert!(handle_op("prompt", &json!({"path": "scripts/a.py", "content": huge})).is_err());
    // Truncation semantics preserved at the cap boundary.
    let out = handle_op(
        "prompt",
        &json!({"path": "scripts/a.py", "content": "abcdef", "max_chars": 0}),
    )
    .unwrap();
    assert!(!out["prompt"].as_str().unwrap().contains("abcdef"));
}

#[test]
fn finding_extra_fields_and_blank_detail() {
    for text in [
        "{\"violations\": [], \"verdict\": \"CLEAN\", \"extra\": 1}",
        "{\"violations\": [{\"law\": \"SLOP\", \"line\": 1, \"detail\": \"big\", \"severity\": 9}], \"verdict\": \"VIOLATIONS_FOUND\"}",
        "{\"violations\": [{\"law\": \"SLOP\", \"line\": 1, \"detail\": \"  \"}], \"verdict\": \"VIOLATIONS_FOUND\"}",
        "{\"violations\": [{\"law\": \"SLOP\", \"line\": 1, \"detail\": \"\"}], \"verdict\": \"VIOLATIONS_FOUND\"}",
    ] {
        let out = handle_op("parse_response", &json!({"text": text})).unwrap();
        assert_eq!(out["verdict"], json!("PARSE_ERROR"), "{text}");
    }
    // Receipt path rejects the same shapes outright.
    assert!(handle_op(
        "receipt",
        &json!({"ts": "t", "findings": [
        {"violations": [], "verdict": "CLEAN", "extra": 1}]})
    )
    .is_err());
    // Detail is prose: internal/edge spacing preserved when non-blank.
    let ok = handle_op("parse_response", &json!({"text":
        "{\"violations\": [{\"law\": \"SLOP\", \"line\": null, \"detail\": \" big function \"}], \"verdict\": \"VIOLATIONS_FOUND\"}"})).unwrap();
    assert_eq!(ok["verdict"], json!("VIOLATIONS_FOUND"));
}

#[test]
fn receipt_ts_model_and_caps() {
    for ts in [
        json!(123),
        json!(true),
        json!({}),
        json!(" "),
        json!(" 2026"),
    ] {
        assert!(
            handle_op("receipt", &json!({"ts": ts, "findings": []})).is_err(),
            "{ts}"
        );
    }
    assert!(handle_op(
        "receipt",
        &json!({"ts": "t", "model": " m", "findings": []})
    )
    .is_err());
    assert!(handle_op("receipt", &json!({"ts": "t", "model": " ", "findings": []})).is_err());
    let many: Vec<_> = (0..100_001)
        .map(|_| json!({"violations": [], "verdict": "CLEAN"}))
        .collect();
    assert!(handle_op("receipt", &json!({"ts": "t", "findings": many})).is_err());
    // Empty findings still PASS; model default preserved.
    let ok = handle_op(
        "receipt",
        &json!({"ts": "2026-12-29T00:00:00Z", "findings": []}),
    )
    .unwrap();
    assert_eq!(ok["status"], json!("PASS"));
    assert_eq!(ok["model"], json!("llama-3.3-70b-versatile"));
}

#[test]
fn recent_filter_path_identity_and_caps() {
    // Padded paths were silently filtered out instead of rejected.
    assert!(handle_op(
        "recent_filter",
        &json!({"changed": [" scripts/a.py"], "existing": ["scripts/a.py"]})
    )
    .is_err());
    assert!(handle_op(
        "recent_filter",
        &json!({"changed": ["scripts/a.py"], "existing": [" scripts/a.py"]})
    )
    .is_err());
    assert!(handle_op("recent_filter", &json!({"changed": [""], "existing": []})).is_err());
    assert!(handle_op(
        "recent_filter",
        &json!({"changed": ["scripts/.py"], "existing": ["scripts/.py"]})
    )
    .is_err());
    let many: Vec<_> = (0..100_001)
        .map(|i| json!(format!("scripts/f{i}.py")))
        .collect();
    assert!(handle_op("recent_filter", &json!({"changed": many, "existing": []})).is_err());
    assert!(handle_op(
        "recent_filter",
        &json!({"changed": [], "existing": [], "max_files": 100_001})
    )
    .is_err());
}

#[test]
fn valid_semantics_preserved() {
    let garbage = handle_op("parse_response", &json!({"text": "not json"})).unwrap();
    assert_eq!(garbage["verdict"], json!("PARSE_ERROR"));
    // Duplicate changed paths dedupe; non-scripts paths filtered, not errors.
    let out = handle_op(
        "recent_filter",
        &json!({
        "changed": ["scripts/a.py", "scripts/a.py", "src/b.py", "README.md"],
        "existing": ["scripts/a.py", "scripts/a.py"]}),
    )
    .unwrap();
    assert_eq!(out["targets"], json!(["scripts/a.py"]));
    let out = handle_op(
        "recent_filter",
        &json!({"changed": [], "existing": [], "max_files": 0}),
    )
    .unwrap();
    assert_eq!(out["targets"], json!([]));
}
