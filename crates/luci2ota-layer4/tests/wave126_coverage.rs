use luci2ota_layer4::{compile_manual, deterministic_set_diff};

const MD: &str = "# 1 Overview\nAlpha body. See → 1.1.\n\n## 1.1 Quickstart\nRun init.\n";

#[test]
fn valid_compile_search_diff_preserved_wave126() {
    let m = compile_manual("Manual", "1.0", MD).unwrap();
    assert_eq!(m.sections.len(), 2);
    assert_eq!(m.lookup("1.1").unwrap().title, "Quickstart");
    assert_eq!(m.search("QUICKSTART").len(), 1);
    assert!(m.search("").is_empty());
    let (added, removed) = deterministic_set_diff(
        &["a".into(), "a".into(), "b".into()],
        &["b".into(), "c".into()],
    );
    assert_eq!(added, vec!["c"]);
    assert_eq!(removed, vec!["a"]);
    assert!(m.render_human_html().contains("sec-1.1"));
}

#[cfg(feature = "membrane")]
#[test]
fn membrane_schema_bounds_match_handler() {
    // Schemas carried no bounds: markdown/title/version/query/id/
    // format/set_diff caps existed only in the handler, so the host
    // gate admitted inputs the handler then rejected.
    use luci2ota_layer4::organelle::manifest;
    use serde_json::json;
    let m = serde_json::to_value(manifest()).unwrap();
    let contract = |op: &str| {
        m["contracts"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["op"] == op)
            .unwrap()["input_schema"]["properties"]
            .clone()
    };
    let compile = contract("compile_manual");
    assert_eq!(
        compile["markdown"]["maxLength"],
        json!(1_048_576),
        "{compile}"
    );
    assert_eq!(compile["title"]["maxLength"], json!(4096), "{compile}");
    assert_eq!(compile["version"]["maxLength"], json!(4096), "{compile}");
    let search = contract("search");
    assert_eq!(search["query"]["maxLength"], json!(4096), "{search}");
    assert_eq!(search["query"]["minLength"], json!(1), "{search}");
    let lookup = contract("lookup");
    assert_eq!(lookup["id"]["maxLength"], json!(64), "{lookup}");
    let render = contract("render");
    assert_eq!(
        render["format"]["enum"],
        json!(["llms_txt", "machine_graph_json", "human_html"]),
        "{render}"
    );
    let diff = contract("set_diff");
    assert_eq!(diff["before"]["maxItems"], json!(4096), "{diff}");
    assert_eq!(diff["before"]["items"]["type"], json!("string"), "{diff}");
    assert_eq!(diff["after"]["items"]["maxLength"], json!(4096), "{diff}");
}

#[cfg(feature = "membrane")]
#[test]
fn membrane_missing_vs_mistyped_and_malformed_lookup_distinct() {
    use luci2ota_layer4::organelle::handle_op;
    use serde_json::json;
    let missing = handle_op("compile_manual", &json!({})).unwrap_err();
    let mistyped = handle_op("compile_manual", &json!({"markdown": 42})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("must be a string"),
        "{}",
        mistyped.message
    );
    let missing = handle_op("lookup", &json!({"markdown": MD})).unwrap_err();
    let mistyped = handle_op("lookup", &json!({"markdown": MD, "id": 42})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(
        mistyped.message.contains("must be a string"),
        "{}",
        mistyped.message
    );
    // Malformed id is a rejection; a well-formed absent id is not_found.
    for id in ["01", " 1.1", "1.1\u{fe0f}", "1..1", ""] {
        let e = handle_op("lookup", &json!({"markdown": MD, "id": id})).unwrap_err();
        assert_eq!(e.code, "rejected", "{id:?}: {} {}", e.code, e.message);
    }
    let e = handle_op("lookup", &json!({"markdown": MD, "id": "9.9"})).unwrap_err();
    assert_eq!(e.code, "not_found", "{} {}", e.code, e.message);
    // Empty / padded / invisible queries rejected, not silently trimmed.
    for q in ["", "  ", " quickstart", "quick\u{202e}start"] {
        assert!(
            handle_op("search", &json!({"markdown": MD, "query": q})).is_err(),
            "query {q:?} accepted"
        );
    }
}

#[test]
fn extended_invisibles_and_title_byte_cap() {
    // Tag chars, Hangul fillers, U+206A, grapheme joiner and Arabic
    // letter mark passed the format-char set in titles/headings.
    // The title cap counted chars while named/documented as bytes.
    for bad in [
        "Man\u{e0041}ual",
        "Man\u{3164}ual",
        "Man\u{206a}ual",
        "Man\u{34f}ual",
        "Man\u{61c}ual",
        "Man\u{115f}ual",
    ] {
        assert!(compile_manual(bad, "1.0", MD).is_err(), "title {bad:?}");
        let md = format!("# 1 Over{bad}view\nBody.\n");
        assert!(
            compile_manual("Manual", "1.0", &md).is_err(),
            "heading {bad:?}"
        );
    }
    // 4096 multibyte chars = 8192 bytes > 4096-byte cap.
    assert!(compile_manual(&"é".repeat(4096), "1.0", MD).is_err());
    assert!(compile_manual(&"é".repeat(2048), "1.0", MD).is_ok());
    // Legitimate emoji variation selector in a prose title stays.
    assert!(compile_manual("Manual ❤️", "1.0", MD).is_ok());
}

#[test]
fn inline_code_xrefs_are_examples_not_references() {
    // Fenced examples were excluded (wave58) but inline code spans
    // still minted dangling cross-references.
    let md = "# 1 Overview\nWrite `→ 9.9` to link. See → 1.1.\n\n## 1.1 Quickstart\nRun `init → 8.8` now.\n";
    let m = compile_manual("Manual", "1.0", md).unwrap();
    assert_eq!(m.sections[0].xrefs, vec!["1.1"]);
    assert!(m.sections[1].xrefs.is_empty(), "{:?}", m.sections[1].xrefs);
    // A real dangling xref outside code still fails closed.
    let bad = "# 1 Overview\nSee → 9.9 and `→ 1.1`.\n";
    assert!(compile_manual("Manual", "1.0", bad).is_err());
}

#[test]
fn deserialized_manual_and_manifest_reject_unknown_fields() {
    // Derived Deserialize accepted unknown fields on the manual,
    // its sections, and the capability manifest/output types.
    let m = compile_manual("Manual", "1.0", MD).unwrap();
    let mut v = serde_json::to_value(&m).unwrap();
    v["extra"] = serde_json::json!(1);
    assert!(
        serde_json::from_value::<luci2ota_layer4::CompiledManual>(v).is_err(),
        "manual unknown field accepted"
    );
    let mut v = serde_json::to_value(&m).unwrap();
    v["sections"][0]["extra"] = serde_json::json!(1);
    assert!(
        serde_json::from_value::<luci2ota_layer4::CompiledManual>(v).is_err(),
        "section unknown field accepted"
    );
    // Clean roundtrip still works.
    let v = serde_json::to_value(&m).unwrap();
    let back: luci2ota_layer4::CompiledManual = serde_json::from_value(v).unwrap();
    assert_eq!(back, m);
}
