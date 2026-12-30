use luci2ota_layer4::{compile_manual, deterministic_set_diff};
const MD: &str = "# 1 Overview\nAlpha body. See → 1.1.\n\n## 1.1 Quickstart\nRun init.\n";
#[test]
fn valid_compile_search_diff_preserved() {
    let m = compile_manual("Manual", "1.0", MD).unwrap();
    assert_eq!(m.sections.len(), 2);
    assert_eq!(m.lookup("1.1").unwrap().title, "Quickstart");
    assert_eq!(m.search("quickstart").len(), 1);
    let (added, removed) = deterministic_set_diff(&["a".into()], &["b".into()]);
    assert_eq!(added, vec!["b"]);
    assert_eq!(removed, vec!["a"]);
}
#[cfg(feature = "membrane")]
#[test]
fn membrane_unknown_fields_rejected() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    // titel typo silently fell back to the default title; limit was ignored.
    assert!(handle_op("compile_manual", &json!({"markdown": MD, "titel": "T"})).is_err());
    assert!(handle_op("search", &json!({"markdown": MD, "query": "a", "limit": 1})).is_err());
    assert!(handle_op(
        "lookup",
        &json!({"markdown": MD, "id": "1", "recursive": true})
    )
    .is_err());
    assert!(handle_op(
        "render",
        &json!({"markdown": MD, "format": "llms_txt", "theme": "dark"})
    )
    .is_err());
    assert!(handle_op(
        "set_diff",
        &json!({"before": [], "after": [], "sorted": false})
    )
    .is_err());
    // Absent title/version/format defaults still preserved.
    let ok = handle_op("compile_manual", &json!({"markdown": MD})).unwrap();
    assert_eq!(ok["title"], json!("manual"));
}
#[cfg(feature = "membrane")]
#[test]
fn membrane_schemas_closed_with_required() {
    use serde_json::json;
    let m = luci2ota_layer4::organelle::manifest();
    assert_eq!(m.contracts.len(), 5);
    for c in &m.contracts {
        assert_eq!(
            c.input_schema["additionalProperties"],
            json!(false),
            "{}",
            c.op
        );
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
        assert!(c.input_schema["required"].is_array(), "{}", c.op);
    }
}
#[test]
fn fenced_code_headings_and_xrefs_not_parsed() {
    // A fenced example heading became a real section; a fenced xref dangled.
    let md = "# 1 Overview\nExample:\n\n```md\n# 2 Example Heading\nSee → 9.9\n```\n\nReal body.\n";
    let m = compile_manual("Manual", "1.0", md).unwrap();
    assert_eq!(m.sections.len(), 1);
    assert!(m.sections[0].xrefs.is_empty());
    assert!(m.sections[0].body.contains("# 2 Example Heading"));
}
#[test]
fn section_count_capped() {
    let mut md = String::new();
    for i in 1..=10_001 {
        md.push_str(&format!("# {i} S{i}\nbody\n"));
    }
    assert!(compile_manual("Manual", "1.0", &md).is_err());
    let mut ok = String::new();
    for i in 1..=100 {
        ok.push_str(&format!("# {i} S{i}\nbody\n"));
    }
    assert_eq!(
        compile_manual("Manual", "1.0", &ok).unwrap().sections.len(),
        100
    );
}
#[cfg(feature = "membrane")]
#[test]
fn membrane_search_truncation_reported() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    let mut md = String::new();
    for i in 1..=100 {
        md.push_str(&format!("# {i} Topic{i}\ncommon body\n"));
    }
    let out = handle_op("search", &json!({"markdown": md, "query": "common"})).unwrap();
    assert_eq!(out["hits"].as_array().unwrap().len(), 64);
    // Truncation was silent: caller could not tell 36 hits were dropped.
    assert_eq!(out["total"], json!(100));
    assert_eq!(out["truncated"], json!(true));
}
