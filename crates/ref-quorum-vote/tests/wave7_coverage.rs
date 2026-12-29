// Wave7 thin-coverage: ref-quorum-vote had 1 manifest test / 273 src LOC.
// Hash expectations computed independently with python hashlib.
use ref_quorum_vote::handle_op;
use serde_json::json;

#[test]
fn slug_rules() {
    assert_eq!(
        handle_op("slug", &json!({"model": "OpenAI/GPT-OSS 20B!"})).unwrap()["slug"],
        "openai-gpt-oss-20b"
    );
    assert_eq!(
        handle_op("slug", &json!({"model": "--a__b--"})).unwrap()["slug"],
        "a-b"
    );
    assert_eq!(
        handle_op("slug", &json!({"model": ""})).unwrap()["slug"],
        ""
    );
}

#[test]
fn extract_verdict_last_wins_word_boundaries_tail() {
    let out = handle_op(
        "extract_verdict",
        &json!({"content": "first UNKNOWN then finally DENIED"}),
    )
    .unwrap();
    assert_eq!(out["verdict"], "DENIED");
    // Substring of a longer word does not count.
    assert_eq!(
        handle_op("extract_verdict", &json!({"content": "DENIEDX"})).unwrap()["verdict"],
        "INVALID"
    );
    assert_eq!(
        handle_op("extract_verdict", &json!({"content": "xDENIED"})).unwrap()["verdict"],
        "INVALID"
    );
    assert_eq!(
        handle_op("extract_verdict", &json!({"content": "no verdict here"})).unwrap()["verdict"],
        "INVALID"
    );
    // Only the last 300 chars are scanned.
    let buried = format!("AUTHORIZED {}", "x".repeat(400));
    assert_eq!(
        handle_op("extract_verdict", &json!({"content": buried})).unwrap()["verdict"],
        "INVALID"
    );
}

#[test]
fn normalize_answer_rules() {
    assert_eq!(
        handle_op("normalize_answer", &json!({"content": "  Hello   WORLD. "})).unwrap()
            ["normalized"],
        "hello world"
    );
    assert_eq!(
        handle_op("normalize_answer", &json!({"content": "\"Yes\""})).unwrap()["normalized"],
        "\"yes"
    );
    let long = "a".repeat(250);
    let out = handle_op("normalize_answer", &json!({"content": long})).unwrap();
    assert_eq!(out["normalized"].as_str().unwrap().len(), 200);
}

#[test]
fn tally_verdict_majority_inconclusive_expired() {
    let maj = handle_op(
        "tally",
        &json!({"type": "verdict", "votes": [
            {"vote": "AUTHORIZED", "valid": true},
            {"vote": "AUTHORIZED", "valid": true},
            {"vote": "DENIED", "valid": true}]}),
    )
    .unwrap();
    assert_eq!(maj["verdict"], "AUTHORIZED");
    assert_eq!(maj["detail"]["majority"], true);
    assert_eq!(maj["detail"]["counts"]["AUTHORIZED"], 2);
    let inc = handle_op(
        "tally",
        &json!({"type": "verdict", "votes": [
            {"vote": "AUTHORIZED", "valid": true},
            {"vote": "DENIED", "valid": true},
            {"vote": "UNKNOWN", "valid": true}]}),
    )
    .unwrap();
    assert_eq!(inc["verdict"], "INCONCLUSIVE");
    assert_eq!(inc["detail"]["majority"], false);
    // Quorum is over ALL votes: 4 votes, 2 valid agreeing -> EXPIRED.
    let exp = handle_op(
        "tally",
        &json!({"type": "verdict", "votes": [
            {"vote": "AUTHORIZED", "valid": true},
            {"vote": "AUTHORIZED", "valid": true},
            {"vote": "DENIED", "valid": false},
            {"vote": "DENIED", "valid": false}]}),
    )
    .unwrap();
    assert_eq!(exp["verdict"], "EXPIRED");
}

#[test]
fn tally_answer_clusters() {
    let out = handle_op(
        "tally",
        &json!({"type": "answer", "votes": [
            {"normalized": "yes", "model": "m1", "valid": true},
            {"normalized": "yes", "model": "m2", "valid": true},
            {"normalized": "no", "model": "m3", "valid": true}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], "yes");
    assert_eq!(out["detail"]["clusters"]["yes"], 2);
    let inc = handle_op(
        "tally",
        &json!({"type": "answer", "votes": [
            {"normalized": "yes", "model": "m1", "valid": true},
            {"normalized": "no", "model": "m2", "valid": true}]}),
    )
    .unwrap();
    assert_eq!(inc["verdict"], "INCONCLUSIVE");
}

#[test]
fn ballot_job_spec_job_output_exact() {
    let b = handle_op(
        "ballot",
        &json!({"type": "verdict", "text": "Is it allowed?  ",
                "now_epoch": 123}),
    )
    .unwrap();
    assert_eq!(b["prompt_hash"], "b02106c34a03c8eb");
    assert_eq!(b["ballot_id"], "bal_b02106c34a03c8eb_00123");
    assert!(b["prompt"]
        .as_str()
        .unwrap()
        .ends_with("AUTHORIZED or UNKNOWN or DENIED.\n\nFinal verdict:"));
    assert_eq!(b["default_voters"].as_array().unwrap().len(), 3);
    let b2 = handle_op(
        "ballot",
        &json!({"type": "answer", "text": "What is 2+2?", "now_epoch": -1}),
    )
    .unwrap();
    assert_eq!(b2["prompt_hash"], "4eafd83effc89903");
    assert_eq!(b2["ballot_id"], "bal_4eafd83effc89903_99999");

    let spec = handle_op(
        "job_spec",
        &json!({"ballot_id": "bal_x_00001", "voter": "OpenAI/GPT-OSS 20B",
                "prompt": "p"}),
    )
    .unwrap();
    assert_eq!(
        spec["idempotency_key"],
        "ballot_bal_x_00001_openai-gpt-oss-20b"
    );
    assert_eq!(spec["input"]["temperature"], 0);
    assert_eq!(spec["input"]["max_tokens"], 512);
    assert_eq!(spec["max_cost"], 0);

    let unknown = handle_op("job_output", &json!({"status": 500, "response": {}})).unwrap();
    assert_eq!(unknown["state"], "unknown");
    let done = handle_op(
        "job_output",
        &json!({"status": 200, "response": {
            "job": {"state": "done"},
            "executions": [{"actual_model": "m-actual"}],
            "receipts": [
                {"result": "error", "id": "r0", "decision": "{}"},
                {"result": "ok", "id": "r1",
                 "decision": "{\"output\":{\"content\":\"AUTHORIZED\"}}"}]}}),
    )
    .unwrap();
    assert_eq!(done["state"], "done");
    assert_eq!(done["content"], "AUTHORIZED");
    assert_eq!(done["receipt_id"], "r1");
    assert_eq!(done["model_actual"], "m-actual");
    assert!(handle_op("nope", &json!({})).is_err());
}
