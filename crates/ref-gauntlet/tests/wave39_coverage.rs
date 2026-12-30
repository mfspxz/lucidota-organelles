use ref_gauntlet::handle_op;
use serde_json::json;

#[test]
fn prompt_and_decision_exact() {
    let out = handle_op("prompt", &json!({"code": "x".repeat(4000)})).unwrap();
    let prompt = out["prompt"].as_str().unwrap();
    assert!(prompt.contains(&"x".repeat(3000)));
    assert!(!prompt.contains(&"x".repeat(3001)));
    assert_eq!(out["model"], json!("llama-3.3-70b-versatile"));
    let out = handle_op(
        "decision",
        &json!({"result":
        {"score": 7, "is_survivor": true, "gen": 3, "name": "hybrid-a"}}),
    )
    .unwrap();
    assert_eq!(out["survivor"], json!(true));
    assert_eq!(out["dst"], json!("gen3_hybrid-a"));
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("prompt", &json!({"code": "x", "model": "y"})).is_err());
    assert!(handle_op("parse_response", &json!({"content": "{}", "strict": true})).is_err());
    assert!(handle_op("decision", &json!({"result": {"score": 3}, "force": true})).is_err());
    assert!(handle_op("leaderboard", &json!({"results": [], "generated": "now"})).is_err());
    assert!(handle_op("prompt", &json!([])).is_err());
}

#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("promp", &json!({})).unwrap_err().code,
        "not_found"
    );
}

#[test]
fn parse_response_validates_subfields() {
    let bad = [
        r#"{"score": 7, "novelty": 99}"#,
        r#"{"score": 7, "correctness": 0}"#,
        r#"{"score": 7, "verdict": 42}"#,
        r#"{"score": 7, "bright_spot": 42}"#,
        r#"{"score": 7, "is_survivor": false}"#,
        r#"{"score": 3, "is_survivor": true}"#,
    ];
    for c in bad {
        let out = handle_op("parse_response", &json!({"content": c})).unwrap();
        assert_eq!(out["ok"], json!(false), "{c}");
    }
    let good = r#"{"score": 7, "novelty": 5, "correctness": 6, "fusion": 4,
        "utility": 8, "verdict": "ok", "bright_spot": null, "is_survivor": true}"#;
    let out = handle_op("parse_response", &json!({"content": good})).unwrap();
    assert_eq!(out["ok"], json!(true));
}

#[test]
fn leaderboard_capped_and_blank_stamp() {
    let results: Vec<_> = (0..100_001).map(|_| json!({"score": 7})).collect();
    assert!(handle_op("leaderboard", &json!({"results": results})).is_err());
    assert!(handle_op("leaderboard", &json!({"results": [], "generated_at": "  "})).is_err());
    let big = "x".repeat(1_000_001);
    assert!(handle_op("prompt", &json!({"code": big})).is_err());
    assert!(handle_op("parse_response", &json!({"content": "x".repeat(1_000_001)})).is_err());
}

#[test]
fn decision_name_stem_exact() {
    for name in [".", ".hidden", "-", "_"] {
        assert!(
            handle_op(
                "decision",
                &json!({"result":
            {"score": 7, "gen": 1, "name": name}})
            )
            .is_err(),
            "{name}"
        );
    }
    let out = handle_op("decision", &json!({"result": {"score": 5}})).unwrap();
    assert_eq!(out["survivor"], json!(false));
    assert_eq!(out["dst"], json!(null));
}
