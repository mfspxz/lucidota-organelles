use ref_quorum_vote::handle_op;
use serde_json::json;
#[test]
fn unknown_fields_and_typos_rejected() {
    assert!(handle_op("slug", &json!({"model":"a/b","bogus":1})).is_err());
    // Typo'd type silently fell into the answer branch.
    assert!(handle_op(
        "tally",
        &json!({"typee":"verdict","votes":[
            {"vote":"AUTHORIZED","valid":true}]})
    )
    .is_err());
    assert!(handle_op("slug", &json!(["a"])).is_err(), "non-object");
}
#[test]
fn unknown_op_not_found_and_type_enum() {
    assert_eq!(
        handle_op("slugg", &json!({})).unwrap_err().code,
        "not_found"
    );
    // Unknown type silently treated as answer ballot in both ops.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdictt","votes":[
            {"normalized":"yes","model":"m1","valid":true}]})
    )
    .is_err());
    assert!(handle_op(
        "ballot",
        &json!({"type":"verdictt","text":"Q?","now_epoch":1})
    )
    .is_err());
}
#[test]
fn vote_identity_and_mistyped_fields() {
    // Mistyped valid silently counted as invalid.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
            {"vote":"AUTHORIZED","valid":"true"},
            {"vote":"AUTHORIZED","valid":true},
            {"vote":"DENIED","valid":true}]})
    )
    .is_err());
    // Missing vote silently counted as "" verdict.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
            {"valid":true},{"valid":true},{"vote":"DENIED","valid":true}]})
    )
    .is_err());
    // Padded vote is a distinct identity from the trimmed verdict.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
            {"vote":" AUTHORIZED ","valid":true},
            {"vote":" AUTHORIZED ","valid":true},
            {"vote":"DENIED","valid":true}]})
    )
    .is_err());
    // Same model voting twice in an answer tally.
    assert!(handle_op(
        "tally",
        &json!({"type":"answer","votes":[
            {"normalized":"yes","model":"m1","valid":true},
            {"normalized":"yes","model":"m1","valid":true},
            {"normalized":"no","model":"m2","valid":true}]})
    )
    .is_err());
    // Unknown fields inside a vote object.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
            {"vote":"AUTHORIZED","valid":true,"bogus":1}]})
    )
    .is_err());
}
#[test]
fn unbounded_inputs_capped() {
    let votes: Vec<_> = (0..100_001)
        .map(|_| json!({"vote":"AUTHORIZED","valid":true}))
        .collect();
    assert!(handle_op("tally", &json!({"type":"verdict","votes":votes})).is_err());
    let long = "x".repeat(1_000_001);
    assert!(handle_op("extract_verdict", &json!({"content":long})).is_err());
    assert!(handle_op(
        "ballot",
        &json!({"type":"answer","text":long,"now_epoch":1})
    )
    .is_err());
}
#[test]
fn ballot_and_job_mistyped_or_blank() {
    // Mistyped now_epoch silently became 0.
    assert!(handle_op(
        "ballot",
        &json!({"type":"answer","text":"Q?","now_epoch":"123"})
    )
    .is_err());
    // Blank ballot text / blank voter / padded ballot_id identities.
    assert!(handle_op(
        "ballot",
        &json!({"type":"answer","text":"   ","now_epoch":1})
    )
    .is_err());
    assert!(handle_op(
        "job_spec",
        &json!({"ballot_id":"bal_x","voter":"  ","prompt":"p"})
    )
    .is_err());
    assert!(handle_op(
        "job_spec",
        &json!({"ballot_id":" bal_x ","voter":"m1","prompt":"p"})
    )
    .is_err());
    // Mistyped status silently became unknown state.
    assert!(handle_op("job_output", &json!({"status":"200","response":{}})).is_err());
}
#[test]
fn valid_semantics_preserved() {
    // Empty slug preserved (pre-existing); absent now_epoch defaults 0.
    assert_eq!(handle_op("slug", &json!({"model":""})).unwrap()["slug"], "");
    let b = handle_op("ballot", &json!({"type":"answer","text":"Q?"})).unwrap();
    assert!(b["ballot_id"].as_str().unwrap().ends_with("_00000"));
    // Non-200 status still unknown state, not an error.
    let out = handle_op("job_output", &json!({"status":500,"response":{}})).unwrap();
    assert_eq!(out["state"], "unknown");
    // Empty normalized answer is a real cluster identity.
    let out = handle_op(
        "tally",
        &json!({"type":"answer","votes":[
            {"normalized":"","model":"m1","valid":true},
            {"normalized":"","model":"m2","valid":true},
            {"normalized":"no","model":"m3","valid":true}]}),
    )
    .unwrap();
    assert_eq!(out["verdict"], "");
}
