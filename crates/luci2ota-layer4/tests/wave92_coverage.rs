use luci2ota_layer4::compile_manual;
const MD: &str = "# 1 Overview\nAlpha body. See → 1.1.\n\n## 1.1 Quickstart\nRun init.\n";

#[test]
fn valid_compile_search_preserved() {
    let m = compile_manual("Manual", "1.0", MD).unwrap();
    assert_eq!(m.sections.len(), 2);
    assert_eq!(m.lookup("1.1").unwrap().title, "Quickstart");
    assert_eq!(m.search("quickstart").len(), 1);
    assert!(m.render_llms_txt().contains("§1.1 Quickstart"));
    assert!(m.render_human_html().contains("sec-1.1"));
}

#[cfg(feature = "membrane")]
#[test]
fn membrane_echoes_bounded_and_shape_explicit() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    let long = format!("{}\u{202e}\n", "x".repeat(5000));
    for (op, input) in [
        (long.as_str(), json!({})),
        ("compile_manual", json!({"markdown": MD, long.clone(): 1})),
        ("render", json!({"markdown": MD, "format": long.clone()})),
        ("lookup", json!({"markdown": MD, "id": long.clone()})),
    ] {
        let e = handle_op(op, &input).unwrap_err();
        assert!(e.message.len() <= 160, "{}: {}", op.len(), e.message.len());
        assert!(!e.message.contains('\u{202e}') && !e.message.contains('\n'));
    }
    // Non-object input was masked as a missing-field error.
    let e = handle_op("compile_manual", &json!(["markdown"])).unwrap_err();
    assert!(e.message.contains("object"), "{}", e.message);
    // Unbounded search query was lowercased against every section.
    let e = handle_op(
        "search",
        &json!({"markdown": MD, "query": "q".repeat(100_000)}),
    )
    .unwrap_err();
    assert!(e.message.contains("query"), "{}", e.message);
}

#[cfg(feature = "membrane")]
#[test]
fn set_diff_identities_canonical_and_budgeted() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    // Padded / invisible / control spellings minted distinct identities.
    for bad in [" a", "a ", "\u{200b}a", "a\u{202e}", "a\nb", ""] {
        assert!(
            handle_op("set_diff", &json!({"before": [bad], "after": []})).is_err(),
            "{bad:?}"
        );
    }
    // 4096 x 4096-byte elements per side had no total budget.
    let big: Vec<String> = (0..4096)
        .map(|i| format!("{i:04}{}", "x".repeat(4092)))
        .collect();
    assert!(handle_op("set_diff", &json!({"before": big, "after": []})).is_err());
    // Internal spaces and unicode identities stay valid.
    let ok = handle_op(
        "set_diff",
        &json!({"before": ["a b", "café"], "after": ["a b"]}),
    )
    .unwrap();
    assert_eq!(ok["removed"], json!(["café"]));
}

#[test]
fn manual_digest_binds_title_and_version() {
    let a = compile_manual("Manual", "1.0", MD).unwrap();
    let b = compile_manual("Other", "1.0", MD).unwrap();
    let c = compile_manual("Manual", "2.0", MD).unwrap();
    assert_ne!(a.manual_digest, b.manual_digest);
    assert_ne!(a.manual_digest, c.manual_digest);
    // Same identity + content still digests identically.
    assert_eq!(
        a.manual_digest,
        compile_manual("Manual", "1.0", MD).unwrap().manual_digest
    );
}

#[test]
fn fence_kind_and_length_respected() {
    // A ~~~ line inside a ``` fence closed it, so the example heading
    // became a real section and the example xref dangled.
    let md =
        "# 1 Overview\nExample:\n\n```md\n~~~\n# 2 Example Heading\nSee → 9.9\n```\n\nReal body.\n";
    let m = compile_manual("Manual", "1.0", md).unwrap();
    assert_eq!(m.sections.len(), 1);
    // A ``` line inside a ```` fence likewise does not close it.
    let md2 = "# 1 Overview\nExample:\n\n````md\n```\n# 2 Example Heading\n````\n\nReal body.\n";
    let m2 = compile_manual("Manual", "1.0", md2).unwrap();
    assert_eq!(m2.sections.len(), 1);
}

#[test]
fn invisible_padded_identities_rejected() {
    // Bidi/format/separator chars are not char::is_control, so they
    // rendered verbatim into llms.txt / HTML identities.
    for bad in [
        " Manual",
        "Manual ",
        "Man\u{202e}ual",
        "Man\u{200b}ual",
        "Man\u{2028}ual",
    ] {
        assert!(compile_manual(bad, "1.0", MD).is_err(), "{bad:?}");
        assert!(compile_manual("Manual", bad, MD).is_err(), "{bad:?}");
    }
    let md = "# 1 Over\u{202e}view\nBody.\n";
    assert!(compile_manual("Manual", "1.0", md).is_err());
    // Ordinary unicode titles stay valid.
    assert!(compile_manual("Manuel café", "1.0", MD).is_ok());
}
