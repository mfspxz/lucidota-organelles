use ref_domain_pack::handle_op;
use serde_json::json;

#[test]
fn workorders_exact() {
    let out = handle_op("workorders", &json!({})).unwrap();
    let wo = out["workorders"].as_array().unwrap();
    assert_eq!(wo.len(), 9);
    assert_eq!(wo[0]["name"], json!("investigative_journalism"));
    assert_eq!(wo[8]["name"], json!("pressure_dossier"));
    assert!(wo[0]["prompt"].as_str().unwrap().contains("ORNAMENT YAML"));
    assert!(wo[0]["out_file"]
        .as_str()
        .unwrap()
        .ends_with("investigative_journalist_pack.yaml"));
    for w in wo {
        assert_eq!(
            w["prompt_chars"].as_u64().unwrap(),
            w["prompt"].as_str().unwrap().chars().count() as u64
        );
        assert!(w["prompt_chars"].as_u64().unwrap() > 100);
    }
    let names: Vec<&str> = wo.iter().map(|w| w["name"].as_str().unwrap()).collect();
    let mut dedup = names.clone();
    dedup.sort();
    dedup.dedup();
    assert_eq!(names.len(), dedup.len(), "unique workorder names");
}

#[test]
fn payload_exact_defaults() {
    let out = handle_op("payload", &json!({"prompt": "hello"})).unwrap();
    assert_eq!(out["model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(out["temperature"], json!(0.15));
    assert_eq!(
        out["max_tokens"],
        json!(2500),
        "absent max_tokens defaults (preserved)"
    );
    assert_eq!(
        out["messages"],
        json!([{"role": "user", "content": "hello"}])
    );
    let out = handle_op("payload", &json!({"prompt": "hi", "max_tokens": 100})).unwrap();
    assert_eq!(out["max_tokens"], json!(100));
}

#[test]
fn payload_reject_malformed() {
    for bad in [
        json!({"prompt": "hi", "max_tokens": "100"}),
        json!({"prompt": "hi", "max_tokens": 0}),
        json!({"prompt": "hi", "max_tokens": -5}),
        json!({"prompt": "hi", "max_tokens": 2.5}),
        json!({"prompt": "hi", "max_tokens": true}),
        json!({"prompt": "hi", "max_tokens": 100000000}),
        json!({"prompt": "   "}),
        json!({"prompt": 42}),
        json!({}),
    ] {
        assert!(handle_op("payload", &bad).is_err(), "{bad}");
    }
    let huge = "x".repeat(200_001);
    assert!(
        handle_op("payload", &json!({"prompt": huge})).is_err(),
        "unbounded prompt"
    );
}

#[test]
fn strip_fences_exact() {
    let out = handle_op("strip_fences", &json!({"content": "```yaml\na: 1\n```"})).unwrap();
    assert_eq!(out["code"], json!("a: 1"));
    assert_eq!(out["bytes"], json!(4));
    let out = handle_op("strip_fences", &json!({"content": "  plain text  "})).unwrap();
    assert_eq!(out["code"], json!("plain text"));
    // Prose before the fence is dropped (upstream extraction, preserved).
    let out = handle_op(
        "strip_fences",
        &json!({"content": "here:\n```py\nx = 1\n```\ndone"}),
    )
    .unwrap();
    assert_eq!(out["code"], json!("x = 1"));
}

#[test]
fn strip_fences_reject_empty() {
    for bad in [
        json!({"content": "```\n```"}),
        json!({"content": "   "}),
        json!({"content": ""}),
        json!({"content": 42}),
        json!({}),
    ] {
        assert!(handle_op("strip_fences", &bad).is_err(), "{bad}");
    }
    let huge = "x".repeat(1_000_001);
    assert!(
        handle_op("strip_fences", &json!({"content": huge})).is_err(),
        "unbounded content"
    );
}

#[test]
fn strip_fences_preserved_quirks_and_unknown_op() {
    let out = handle_op("strip_fences", &json!({"content": "```code```"})).unwrap();
    assert_eq!(out["code"], json!("code"));
    let out = handle_op("strip_fences", &json!({"content": "```py\nx = 1"})).unwrap();
    assert_eq!(out["code"], json!("x = 1"), "unterminated fence preserved");
    assert!(handle_op("nope", &json!({})).is_err());
}
