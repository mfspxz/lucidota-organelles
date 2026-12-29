use ref_gauntlet::handle_op;
use serde_json::json;

#[test]
fn prompt_exact() {
    let out = handle_op("prompt", &json!({"code": "fn main() {}"})).unwrap();
    assert_eq!(out["model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(out["temperature"], json!(0.3));
    assert_eq!(out["max_tokens"], json!(300));
    let prompt = out["prompt"].as_str().unwrap();
    assert!(prompt.contains("CODE:\nfn main() {}"), "{prompt}");
    assert!(prompt.contains("{\"score\":"), "{prompt}");
    assert!(!prompt.contains("{{"), "{prompt}");
    // Code truncated to 3000 chars (template carries no capital Z).
    let big = handle_op("prompt", &json!({"code": "Z".repeat(4000)})).unwrap();
    assert_eq!(big["prompt"].as_str().unwrap().matches('Z').count(), 3000);
}

#[test]
fn parse_response_exact() {
    let out = handle_op(
        "parse_response",
        &json!({"content": "{\"score\": 7, \"novelty\": 8}"}),
    )
    .unwrap();
    assert_eq!(out["ok"], json!(true));
    assert_eq!(out["result"]["score"], json!(7));
    let fenced = handle_op(
        "parse_response",
        &json!({"content": "```json\n{\"score\": 6}\n```"}),
    )
    .unwrap();
    assert_eq!(fenced["ok"], json!(true));
    assert_eq!(fenced["result"]["score"], json!(6));
    for bad in [
        "nope",
        "42",
        "[1,2]",
        "{\"score\": \"7\"}",
        "{\"score\": 99}",
        "{\"score\": 0}",
        "{\"novelty\": 8}",
    ] {
        let out = handle_op("parse_response", &json!({"content": bad})).unwrap();
        assert_eq!(out["ok"], json!(false), "{bad}");
        assert_eq!(out["result"], json!(null), "{bad}");
    }
}

#[test]
fn decision_exact() {
    let win = handle_op(
        "decision",
        &json!({"result": {"score": 9, "is_survivor": true,
                           "gen": 2, "name": "alpha"}}),
    )
    .unwrap();
    assert_eq!(win["survivor"], json!(true));
    assert_eq!(win["score"], json!(9.0));
    assert_eq!(win["dst"], json!("gen2_alpha"));
    let lose = handle_op(
        "decision",
        &json!({"result": {"score": 5, "is_survivor": false,
                           "gen": 2, "name": "alpha"}}),
    )
    .unwrap();
    assert_eq!(lose["survivor"], json!(false));
    assert_eq!(lose["dst"], json!(null));
    // Boundary score 6 survives; is_survivor may be absent.
    let edge = handle_op(
        "decision",
        &json!({"result": {"score": 6, "gen": 0, "name": "b"}}),
    )
    .unwrap();
    assert_eq!(edge["survivor"], json!(true));
    assert_eq!(edge["dst"], json!("gen0_b"));
}

#[test]
fn leaderboard_exact() {
    let out = handle_op(
        "leaderboard",
        &json!({"results": [{"score": 9, "name": "a"}, {"score": 5, "name": "b"},
                            {"score": 7, "name": "c"}, {"score": 7, "name": "d"}],
                "generated_at": "2026-12-29"}),
    )
    .unwrap();
    assert_eq!(out["total_evaluated"], json!(4));
    assert_eq!(out["survivors"], json!(3));
    assert_eq!(out["survival_rate"], json!("75.0%"));
    let top = out["top_10"].as_array().unwrap();
    assert_eq!(top.len(), 3);
    assert_eq!(top[0]["name"], json!("a"));
    // Stable sort: equal scores keep input order c before d.
    assert_eq!(top[1]["name"], json!("c"));
    assert_eq!(top[2]["name"], json!("d"));
    assert_eq!(out["generated_at"], json!("2026-12-29"));
    let empty = handle_op("leaderboard", &json!({"results": []})).unwrap();
    assert_eq!(empty["total_evaluated"], json!(0));
    assert_eq!(empty["survivors"], json!(0));
    assert_eq!(empty["survival_rate"], json!("0.0%"));
    assert_eq!(empty["top_10"], json!([]));
}

#[test]
fn malformed_decision_rejected() {
    for bad in [
        json!({}),
        json!({"result": "x"}),
        json!({"result": {"score": "9", "gen": 1, "name": "a"}}),
        json!({"result": {"score": 99, "gen": 1, "name": "a"}}),
        json!({"result": {"score": 0, "gen": 1, "name": "a"}}),
        json!({"result": {"score": 5.5, "gen": 1, "name": "a"}}),
        json!({"result": {"score": 9, "is_survivor": "true", "gen": 1, "name": "a"}}),
        // is_survivor contradicting the score>=6 rule.
        json!({"result": {"score": 9, "is_survivor": false, "gen": 1, "name": "a"}}),
        json!({"result": {"score": 3, "is_survivor": true, "gen": 1, "name": "a"}}),
        json!({"result": {"score": 9, "gen": "2", "name": "a"}}),
        json!({"result": {"score": 9, "name": "a"}}),
        json!({"result": {"score": 9, "gen": 1, "name": ""}}),
        json!({"result": {"score": 9, "gen": 1, "name": "../x"}}),
        json!({"result": {"score": 9, "gen": 1, "name": "a/b"}}),
        json!({"result": {"score": 9, "gen": 1, "name": 7}}),
    ] {
        assert!(handle_op("decision", &bad).is_err(), "{bad}");
    }
}

#[test]
fn malformed_prompt_and_leaderboard_rejected() {
    for bad in [
        json!({"code": ""}),
        json!({"code": "  "}),
        json!({"code": 7}),
        json!({}),
    ] {
        assert!(handle_op("prompt", &bad).is_err(), "{bad}");
    }
    for bad in [
        json!({"results": "x"}),
        json!({"results": [{"score": "9"}]}),
        json!({"results": [{"score": 99}]}),
        json!({"results": [7]}),
        json!({"results": [{"name": "a"}]}),
        json!({"results": [], "generated_at": 7}),
        json!({}),
    ] {
        assert!(handle_op("leaderboard", &bad).is_err(), "{bad}");
    }
}
