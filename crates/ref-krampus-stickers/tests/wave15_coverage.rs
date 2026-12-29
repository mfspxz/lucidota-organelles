use ref_krampus_stickers::handle_op;
use serde_json::json;
fn approx(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-12, "{a} != {b}");
}

#[test]
fn normalize_exact() {
    let out = handle_op("normalize", &json!({"text": "  a  b\tc\nd "})).unwrap();
    assert_eq!(out["normalized"], json!("a b c d"));
    assert_eq!(out["token_count"], json!(4));
    let empty = handle_op("normalize", &json!({"text": "   "})).unwrap();
    assert_eq!(empty["normalized"], json!(""));
    assert_eq!(empty["token_count"], json!(0));
}

#[test]
fn entropy_exact() {
    for (text, want) in [
        ("", 0.0),
        ("aaaa", 0.0),
        ("ab", 1.0),
        ("abcd", 2.0),
        ("aab", 0.9182958340544896),
    ] {
        let out = handle_op("entropy", &json!({"text": text})).unwrap();
        approx(out["entropy"].as_f64().unwrap(), want);
    }
}

#[test]
fn links_exact() {
    let out = handle_op(
        "links",
        &json!({"text": "see [doc](notes/a.md) and [[Target Page|the target]] plus https://example.com/x. again [doc](notes/a.md)"}),
    )
    .unwrap();
    assert_eq!(
        out["links"],
        json!([
            {"link_kind": "markdown", "raw_target": "notes/a.md",
             "anchor_text": "doc", "source": "markdown_link"},
            {"link_kind": "wikilink", "raw_target": "Target Page",
             "anchor_text": "the target", "source": "wikilink"},
            {"link_kind": "url", "raw_target": "https://example.com/x",
             "anchor_text": "https://example.com/x", "source": "bare_url"}])
    );
    // Wikilink without anchor, fragment stripped from target.
    let wiki = handle_op("links", &json!({"text": "[[Page#section]]"})).unwrap();
    assert_eq!(wiki["links"][0]["raw_target"], json!("Page"));
    assert_eq!(wiki["links"][0]["anchor_text"], json!("Page"));
}

#[test]
fn sticker_score_and_river_label_exact() {
    for (v, fs, want) in [
        (1.0, 4.0, 2500),
        (0.0, 4.0, 0),
        (4.0, 4.0, 10000),
        (5.0, 4.0, 10000),
        (-1.0, 4.0, 0),
    ] {
        let out = handle_op("sticker_score", &json!({"value": v, "full_scale": fs})).unwrap();
        assert_eq!(out["score"], json!(want), "{v}/{fs}");
    }
    let label = |features: serde_json::Value, kind: &str| {
        handle_op(
            "river_label",
            &json!({"features": features, "component_kind": kind}),
        )
        .unwrap()["label"]
            .clone()
    };
    // Precedence: velocity beats discipline; thresholds are strict >.
    assert_eq!(
        label(
            json!({"telemetry_manic_velocity": 3, "telemetry_protocol_discipline": 9}),
            ""
        ),
        json!("rapidthink_velocity")
    );
    assert_eq!(
        label(
            json!({"telemetry_manic_velocity": 2, "telemetry_protocol_discipline": 5}),
            ""
        ),
        json!("subtle_knife_discipline")
    );
    assert_eq!(
        label(
            json!({"telemetry_manic_velocity": 2, "telemetry_protocol_discipline": 4}),
            ""
        ),
        json!("archive_component")
    );
    assert_eq!(
        label(
            json!({"telemetry_agent_symmetry_ratio": 0.65,
                   "telemetry_collaborative_terms": 3, "telemetry_command_terms": 3}),
            ""
        ),
        json!("cybernetic_merge")
    );
    assert_eq!(
        label(json!({"goal_signal": 1}), "python_function"),
        json!("goal_or_todo")
    );
    assert_eq!(
        label(json!({}), "python_function"),
        json!("algorithm_or_tool")
    );
    assert_eq!(
        label(json!({}), "markdown_chunk"),
        json!("institutional_memory")
    );
    assert_eq!(label(json!({}), ""), json!("archive_component"));
}

#[test]
fn links_empty_targets_not_extracted() {
    // Empty wikilinks and hostless bare schemes are not links.
    for text in [
        "[[]]",
        "[[|anchor]]",
        "[[#frag]]",
        "go http:// now",
        "[a]()",
    ] {
        let out = handle_op("links", &json!({"text": text})).unwrap();
        assert_eq!(out["links"], json!([]), "{text}");
    }
    // A markdown URL is extracted once, not again as a bare URL.
    let out = handle_op("links", &json!({"text": "[a](https://example.com/x)"})).unwrap();
    assert_eq!(out["links"].as_array().unwrap().len(), 1, "{out}");
    assert_eq!(out["links"][0]["anchor_text"], json!("a"));
    assert!(handle_op("links", &json!({"text": 7})).is_err());
    assert!(handle_op("normalize", &json!({})).is_err());
    assert!(handle_op("entropy", &json!({"text": null})).is_err());
}

#[test]
fn score_and_river_malformed_rejected() {
    for bad in [
        json!({"value": 1, "full_scale": 0}),
        json!({"value": 1, "full_scale": -4}),
        json!({"value": "1", "full_scale": 4}),
        json!({"value": 1}),
        json!({"full_scale": 4}),
    ] {
        assert!(handle_op("sticker_score", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({}),
        json!({"features": []}),
        json!({"features": "x"}),
        json!({"features": {"telemetry_manic_velocity": "fast"}}),
        json!({"features": {"goal_signal": true}}),
        json!({"features": {}, "component_kind": 7}),
    ] {
        assert!(handle_op("river_label", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
