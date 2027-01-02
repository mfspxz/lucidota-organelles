//! Wave159 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
//! Organelle assertions need --features membrane scoped (workspace unifies).
use router_capindex::{build_index, can_feed, tokenize, Compat, TypeExpr};
#[cfg(feature = "membrane")]
use serde_json::{json, Value};
fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ci159-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[cfg(feature = "membrane")]
fn call(op: &str, input: Value) -> Result<Value, organelle_host::OrganelleError> {
    router_capindex::organelle::handle_op(op, &input)
}
#[test]
fn valid_semantics_preserved_wave159() {
    assert_eq!(
        TypeExpr::parse("Verified<Text>").unwrap().to_string(),
        "Verified<Text>"
    );
    assert_eq!(
        can_feed(
            &TypeExpr::Verified(Box::new(TypeExpr::Text)),
            &TypeExpr::Text
        ),
        Compat::Compatible
    );
    assert_eq!(
        tokenize("camelCase Digest"),
        vec!["camel", "case", "digest"]
    );
    #[cfg(feature = "membrane")]
    {
        let out = call(
            "can_feed",
            json!({"producer":"Verified<Text>","consumer":"Text"}),
        )
        .unwrap();
        assert_eq!(out["compat"], json!("Compatible"));
    }
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    // Extended invisibles split the word that renders as one token.
    assert_eq!(tokenize("dig\u{2800}est"), vec!["digest"]);
    assert_eq!(tokenize("dig\u{e0001}est"), vec!["digest"]);
    assert_eq!(tokenize("dig\u{2065}est"), vec!["digest"]);
    // Row-id lookalikes were distinct identities.
    let dir = tmpdir("id");
    std::fs::write(
        dir.join("r.jsonl"),
        "{\"id\":\"cap/a\\u2800\",\"name\":\"x\",\"state\":\"proven\"}\n",
    )
    .unwrap();
    std::fs::write(dir.join("d.jsonl"), "").unwrap();
    let e = build_index(&dir.join("r.jsonl"), &dir.join("d.jsonl")).unwrap_err();
    assert!(!e.contains('\u{2800}'), "id echo leaked {e:?}");
    #[cfg(feature = "membrane")]
    {
        let field = format!("admin\u{2800}{}", "x".repeat(200));
        let mut input = json!({"text": "hi"});
        input[field] = json!(true);
        let e = call("tokenize", input).unwrap_err();
        assert!(!e.message.contains('\u{2800}'), "leaked {:?}", e.message);
        assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    #[cfg(feature = "membrane")]
    {
        let m = call("can_feed", json!({"consumer": "Text"}))
            .unwrap_err()
            .message;
        assert!(m.contains("producer") && m.contains("missing"), "{m}");
        let m = call("can_feed", json!({"producer": null, "consumer": "Text"}))
            .unwrap_err()
            .message;
        assert!(m.contains("producer") && m.contains("null"), "{m}");
        let m = call("can_feed", json!({"producer": 3, "consumer": "Text"}))
            .unwrap_err()
            .message;
        assert!(m.contains("producer") && m.contains("number"), "{m}");
        let m = call("tokenize", json!({})).unwrap_err().message;
        assert!(m.contains("text") && m.contains("missing"), "{m}");
        let m = call("tokenize", json!({"text": null})).unwrap_err().message;
        assert!(m.contains("text") && m.contains("null"), "{m}");
        let m = call("index_query", json!({"required_output": "Digest"}))
            .unwrap_err()
            .message;
        assert!(m.contains("registry_rows") && m.contains("missing"), "{m}");
        let m = call(
            "index_query",
            json!({"registry_rows": null, "required_output": "Digest"}),
        )
        .unwrap_err()
        .message;
        assert!(m.contains("registry_rows") && m.contains("null"), "{m}");
        let m = call(
            "index_query",
            json!({"registry_rows": [], "required_output": "Digest", "draft_rows": null}),
        )
        .unwrap_err()
        .message;
        assert!(m.contains("draft_rows") && m.contains("null"), "{m}");
    }
    #[cfg(not(feature = "membrane"))]
    assert_eq!(tokenize("dig\u{2800}est"), vec!["digest"]);
}
#[test]
fn non_object_and_core_char_caps() {
    #[cfg(feature = "membrane")]
    {
        for (v, word) in [
            (json!([]), "array"),
            (json!(null), "null"),
            (json!("x"), "string"),
            (json!(1), "number"),
        ] {
            let e = call("tokenize", v).unwrap_err();
            assert!(
                e.message.contains("object") && e.message.contains(word),
                "{word}: {}",
                e.message
            );
            assert_eq!(e.code, "rejected");
        }
        // Core: schema maxLength counts characters; the handler
        // counted bytes and refused schema-valid multibyte input.
        let text = "é".repeat(200_000);
        let out = call("tokenize", json!({"text": text})).unwrap();
        assert_eq!(out["tokens"].as_array().unwrap().len(), 1);
        let tag = "é".repeat(100);
        let out = call(
            "sqlite_roundtrip",
            json!({"registry_rows": [{"id":"cap/a","name":"x","state":"proven"}], "tag": tag}),
        )
        .unwrap();
        assert_eq!(out["dump_equal"], json!(true));
        let class = "é".repeat(100);
        let out = call(
            "index_query",
            json!({"registry_rows": [], "required_output": "Digest", "problem_class": class}),
        )
        .unwrap();
        assert_eq!(out["capabilities"], json!(0));
    }
    #[cfg(not(feature = "membrane"))]
    assert_eq!(tokenize("dig\u{e0001}est"), vec!["digest"]);
}
#[test]
fn manifest_mutation_and_schema_declared() {
    #[cfg(feature = "membrane")]
    {
        let m = serde_json::to_value(router_capindex::organelle::manifest()).unwrap();
        for c in m["contracts"].as_array().unwrap() {
            assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
        }
        let s = m.to_string();
        for needle in ["invisible", "missing", "null", "characters"] {
            assert!(s.contains(needle), "missing {needle}: {s}");
        }
    }
    #[cfg(not(feature = "membrane"))]
    assert_eq!(tokenize("dig\u{2065}est"), vec!["digest"]);
}
#[test]
fn defect_unknown_op_lookalike_not_accepted() {
    #[cfg(feature = "membrane")]
    {
        assert!(call("tokenize\u{2800}", json!({"text": "hi"})).is_err());
        let e = call("can_feed\u{e0001}", json!({})).unwrap_err();
        assert!(!e.message.contains('\u{e0001}'), "{:?}", e.message);
    }
    #[cfg(not(feature = "membrane"))]
    assert!(TypeExpr::parse("Text\u{2800}").is_err());
    // Type lookalike echo masked.
    let e = TypeExpr::parse(&format!("Text\u{2800}{}", "x".repeat(200))).unwrap_err();
    assert!(!e.contains('\u{2800}'), "{e:?}");
    assert!(e.contains('\u{2026}'), "no marker {e:?}");
}
