use luci2ota_layer4::{compile_manual, deterministic_set_diff};

const MD: &str = "# 1 Overview\nAlpha body. See → 1.10 and → 1.2.\n\n## 1.10 Tenth\nTenth body.\n\n## 1.2 Second\nSecond body café.\n\n# 2 Later\nLater body.\n";

#[test]
fn exact_structure_numeric_child_and_xref_order() {
    let m = compile_manual("Manual", "1.0", MD).unwrap();
    assert_eq!(m.sections.len(), 4);
    assert_eq!(m.sections[0].children, vec!["1.2", "1.10"]);
    assert_eq!(m.sections[0].xrefs, vec!["1.2", "1.10"]);
    assert_eq!(m.sections[1].parent.as_deref(), Some("1"));
    assert_eq!(m.sections[1].level, 2);
    assert_eq!(m.lookup("1.2").unwrap().title, "Second");
    assert!(m.lookup("1.3").is_none());
    // Deterministic: same input, identical manual incl digests.
    assert_eq!(m, compile_manual("Manual", "1.0", MD).unwrap());
}

#[test]
fn malformed_section_ids_rejected() {
    for md in [
        "# 1..2 Double dot\nBody.\n",
        "# 01 Leading zero\nBody.\n",
        "# 0 Zero\nBody.\n",
        "# 1 A\n## 1.01 B\nBody.\n",
        "# 1 A\n## 1.0 B\nBody.\n",
        "# 1.1.1.1.1.1.1 Too deep\nBody.\n",
        "### 1 Hash mismatch\nBody.\n",
        "# 1 A\n# 1.1 Hash mismatch child\nBody.\n",
    ] {
        assert!(compile_manual("T", "1", md).is_err(), "{md:?}");
    }
}

#[test]
fn empty_or_injecting_title_version_and_preamble_rejected() {
    assert!(compile_manual("", "1", MD).is_err());
    assert!(compile_manual("  ", "1", MD).is_err());
    assert!(compile_manual("T", "", MD).is_err());
    assert!(compile_manual("T\n# fake", "1", MD).is_err());
    assert!(compile_manual("T", "1\nformat: forged", MD).is_err());
    assert!(compile_manual(&"t".repeat(4097), "1", MD).is_err());
    // Non-blank preamble before first heading is not silently dropped.
    assert!(compile_manual("T", "1", "lost preamble\n# 1 A\nBody.\n").is_err());
    // Blank preamble is fine.
    assert!(compile_manual("T", "1", "\n\n# 1 A\nBody.\n").is_ok());
    // Oversize markdown rejected direct, not only at the membrane.
    let big = format!("# 1 A\n{}", "x".repeat(16_777_217));
    assert!(compile_manual("T", "1", &big).is_err());
}

#[test]
fn renders_escape_and_parse_exactly() {
    let md = "# 1 A & <B> \"Q\"\nBody <script>alert(1)</script> & more.\n";
    let m = compile_manual("T <&>", "1", md).unwrap();
    let html = m.render_human_html();
    assert!(html.contains("A &amp; &lt;B&gt; &quot;Q&quot;"), "{html}");
    assert!(!html.contains("<script>"));
    let llms = m.render_llms_txt();
    assert!(llms.contains("format: machine-recall-index/v1"));
    assert!(llms.contains("§1 A & <B>"));
    let graph: serde_json::Value = serde_json::from_str(&m.render_machine_graph_json()).unwrap();
    assert_eq!(graph["sections"][0]["id"], serde_json::json!("1"));
    assert_eq!(graph["title"], serde_json::json!("T <&>"));
}

#[test]
fn search_unicode_case_insensitive_and_set_diff_exact() {
    let m = compile_manual("Manual", "1.0", MD).unwrap();
    assert_eq!(m.search("CAFÉ").len(), 1);
    assert_eq!(m.search("café")[0].id, "1.2");
    assert!(m.search("  ").is_empty());
    assert!(m.search("absent").is_empty());
    let (added, removed) = deterministic_set_diff(
        &["b".into(), "a".into(), "a".into()],
        &["c".into(), "b".into(), "c".into()],
    );
    assert_eq!(added, vec!["c"]);
    assert_eq!(removed, vec!["a"]);
    let (added, removed) = deterministic_set_diff(&[], &[]);
    assert!(added.is_empty() && removed.is_empty());
}

#[cfg(feature = "membrane")]
#[test]
fn membrane_strict_present_fields_absent_defaults_preserved() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    // Absent title/version/format keep their defaults.
    let ok = handle_op("compile_manual", &json!({"markdown": MD})).unwrap();
    assert_eq!(ok["title"], json!("manual"));
    assert_eq!(ok["version"], json!("0.1.0"));
    let r = handle_op("render", &json!({"markdown": MD})).unwrap();
    assert_eq!(r["format"], json!("llms_txt"));
    // Present but mistyped must not silently default.
    assert!(handle_op("compile_manual", &json!({"markdown": MD, "title": 1})).is_err());
    assert!(handle_op("compile_manual", &json!({"markdown": MD, "version": null})).is_err());
    assert!(handle_op("render", &json!({"markdown": MD, "format": 1})).is_err());
    // Non-string set_diff elements must not be silently dropped.
    assert!(handle_op("set_diff", &json!({"before": ["a", 1], "after": ["a"]})).is_err());
    let d = handle_op("set_diff", &json!({"before": ["a"], "after": ["b"]})).unwrap();
    assert_eq!(d["added"], json!(["b"]));
    assert_eq!(d["removed"], json!(["a"]));
}
