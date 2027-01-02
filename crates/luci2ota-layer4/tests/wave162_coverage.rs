use luci2ota_layer4::compile_manual;

const MD: &str = "# 1 Overview\nAlpha body. See → 1.1.\n\n## 1.1 Quickstart\nRun init.\n";

#[test]
fn valid_compile_and_emoji_prose_preserved_wave162() {
    let m = compile_manual("Manual \u{1f468}\u{200d}\u{1f4bb}", "1.0", MD).unwrap();
    assert_eq!(m.sections.len(), 2);
    assert_eq!(m.lookup("1.1").unwrap().title, "Quickstart");
    assert!(m.render_llms_txt().contains("Quickstart"));
}

#[cfg(feature = "membrane")]
#[test]
fn extended_invisibles_rejected_everywhere() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    // U+E0100 (variation selector supplement) minted lookalike
    // titles/queries/set-diff identities and headings.
    assert!(compile_manual("Manual\u{e0100}", "1.0", MD).is_err());
    assert!(compile_manual("Manual", "1.0\u{e0100}", MD).is_err());
    assert!(compile_manual("Manual", "1.0", "# 1 Overview\u{e0100}\nBody.\n").is_err());
    assert!(
        handle_op(
            "search",
            &json!({"markdown": MD, "query": "quick\u{e0100}"})
        )
        .is_err(),
        "invisible query accepted"
    );
    assert!(
        handle_op("set_diff", &json!({"before": ["a\u{e0100}"], "after": []})).is_err(),
        "invisible set_diff element accepted"
    );
}

#[cfg(feature = "membrane")]
#[test]
fn missing_null_mistyped_shape_named() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    let missing = handle_op("compile_manual", &json!({})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    for (input, shape) in [
        (json!({"markdown": null}), "null"),
        (json!({"markdown": 42}), "number"),
        (json!({"markdown": []}), "array"),
        (json!({"markdown": MD, "title": null}), "null"),
        (json!({"markdown": MD, "format": true}), "boolean"),
    ] {
        let op = if input.get("format").is_some() {
            "render"
        } else {
            "compile_manual"
        };
        let e = handle_op(op, &input).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{input} shape {shape} not named: {}",
            e.message
        );
    }
    let e = handle_op("set_diff", &json!({"before": null, "after": []})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = handle_op("set_diff", &json!({"before": [42], "after": []})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
}

#[cfg(feature = "membrane")]
#[test]
fn non_object_and_unknown_field_shape_named() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    for (input, shape) in [
        (json!([]), "array"),
        (json!("x"), "string"),
        (json!(42), "number"),
    ] {
        let e = handle_op("compile_manual", &input).unwrap_err();
        assert!(
            e.message.contains(shape),
            "{input} shape not named: {}",
            e.message
        );
    }
    let e = handle_op(
        "compile_manual",
        &json!({"markdown": MD, "titel\u{e0100}": 42}),
    )
    .unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
    assert!(
        !e.message.contains('\u{e0100}'),
        "echo unmasked: {}",
        e.message
    );
    let e = handle_op("nope\u{e0100}", &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}'),
        "op echo unmasked: {}",
        e.message
    );
}

#[test]
fn body_invisibles_rejected_prose_joiners_kept() {
    // Body text rendered verbatim into llms.txt/HTML: bidi/tag/
    // filler invisibles in a section body were never checked.
    for bad in ['\u{e0100}', '\u{202e}', '\u{2800}', '\u{17b4}'] {
        let md = format!("# 1 Overview\nBody{bad}text.\n");
        assert!(
            compile_manual("Manual", "1.0", &md).is_err(),
            "body {bad:?} accepted"
        );
    }
    // Emoji ZWJ + variation selector in prose stays content.
    let md = "# 1 Overview\nDev \u{1f468}\u{200d}\u{1f4bb} \u{2764}\u{fe0f} body.\n";
    assert!(compile_manual("Manual", "1.0", md).is_ok());
}

#[cfg(feature = "membrane")]
#[test]
fn lookup_depth_capped_and_manifest_declares_strict() {
    use luci2ota_layer4::organelle::{handle_op, manifest};
    use serde_json::json;
    // Depth 7 exceeds MAX_SECTION_DEPTH: malformed, not not_found.
    let e = handle_op("lookup", &json!({"markdown": MD, "id": "1.1.1.1.1.1.1"})).unwrap_err();
    assert!(
        e.message.contains("canonical"),
        "deep lookup id not malformed-class: {}",
        e.message
    );
    let m = serde_json::to_value(manifest()).unwrap();
    let desc = m["description"].as_str().unwrap_or("");
    assert!(
        desc.contains("strict invisible/missing-null-mistyped"),
        "manifest lacks strict declaration: {desc}"
    );
    for c in m["contracts"].as_array().unwrap() {
        let d = c["description"].as_str().unwrap_or("");
        assert!(
            d.contains("strict invisible/missing-null-mistyped"),
            "{} contract lacks strict declaration: {d}",
            c["op"]
        );
    }
}
