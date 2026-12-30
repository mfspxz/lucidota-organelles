use ref_quorum_vote::{handle_op, manifest};
use serde_json::json;
#[test]
fn valid_semantics_preserved80() {
    // Empty slug / absent now_epoch / empty normalized / non-200 unknown pinned.
    assert_eq!(handle_op("slug", &json!({"model":""})).unwrap()["slug"], "");
    let b = handle_op("ballot", &json!({"type":"answer","text":"Q?"})).unwrap();
    assert!(b["ballot_id"].as_str().unwrap().ends_with("_00000"));
    let out = handle_op("job_output", &json!({"status":500,"response":{}})).unwrap();
    assert_eq!(out["state"], "unknown");
}
#[test]
fn manifest_schemas_closed80() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        let s = &c["input_schema"];
        assert_eq!(s["additionalProperties"], json!(false), "{}", c["op"]);
        let keys: &[&str] = match c["op"].as_str().unwrap() {
            "slug" => &["model"],
            "extract_verdict" | "normalize_answer" => &["content"],
            "tally" => &["type", "votes"],
            "ballot" => &["type", "text", "now_epoch"],
            "job_spec" => &["ballot_id", "voter", "prompt"],
            "job_output" => &["status", "response"],
            other => panic!("unexpected op {other}"),
        };
        for k in keys {
            assert!(s["properties"].get(k).is_some(), "{} {k}", c["op"]);
        }
        if c["op"] == "ballot" {
            // now_epoch is optional (absent defaults 0) but schema required it.
            let req = s["required"].as_array().unwrap();
            assert!(!req.contains(&json!("now_epoch")));
        }
    }
}
#[test]
fn echo_and_identity_budget80() {
    let mut i = json!({"model":"a/b"});
    i["z".repeat(5000)] = json!(1);
    assert!(handle_op("slug", &i).unwrap_err().message.len() < 200);
    assert!(
        handle_op(&"z".repeat(5000), &json!({}))
            .unwrap_err()
            .message
            .len()
            < 200
    );
    // Identities unbounded / control characters accepted.
    let long = "m".repeat(5000);
    assert!(handle_op(
        "tally",
        &json!({"type":"answer","votes":[
        {"normalized":"yes","model":long,"valid":true},
        {"normalized":"yes","model":"m2","valid":true},
        {"normalized":"no","model":"m3","valid":true}]})
    )
    .is_err());
    assert!(handle_op(
        "job_spec",
        &json!({"ballot_id":"bal_x","voter":"a\u{1}b",
        "prompt":"p"})
    )
    .is_err());
    // No total vote-text budget: 300 votes x 4000-char normalized.
    let votes: Vec<_> = (0..300)
        .map(|i| {
            json!({"normalized":"n".repeat(4000),
        "model":format!("m{i}"),"valid":true})
        })
        .collect();
    assert!(handle_op("tally", &json!({"type":"answer","votes":votes})).is_err());
}
#[test]
fn validation_before_bypass80() {
    // Absent status fell into the non-200 bypass; malformed response
    // was never validated before the bypass.
    assert!(handle_op("job_output", &json!({"response":{}})).is_err());
    assert!(handle_op("job_output", &json!({"status":500})).is_err());
    assert!(handle_op("job_output", &json!({"status":500,"response":"x"})).is_err());
    // Mistyped optional now_epoch masked by blank text.
    let e = handle_op(
        "ballot",
        &json!({"type":"answer","text":"  ",
        "now_epoch":"1"}),
    )
    .unwrap_err();
    assert!(e.message.contains("now_epoch"), "{}", e.message);
}
#[test]
fn asymmetric_dedup_and_mistyped_ignored80() {
    // Duplicate model rejected in answer tally but not verdict tally.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
        {"vote":"AUTHORIZED","model":"m1","valid":true},
        {"vote":"AUTHORIZED","model":"m1","valid":true},
        {"vote":"DENIED","model":"m2","valid":true}]})
    )
    .is_err());
    // Mistyped-but-present fields ignored across branches.
    assert!(handle_op(
        "tally",
        &json!({"type":"verdict","votes":[
        {"vote":"AUTHORIZED","model":7,"valid":true},
        {"vote":"AUTHORIZED","valid":true},
        {"vote":"DENIED","valid":true}]})
    )
    .is_err());
    assert!(handle_op(
        "tally",
        &json!({"type":"answer","votes":[
        {"normalized":"yes","model":"m1","vote":7,"valid":true},
        {"normalized":"yes","model":"m2","valid":true},
        {"normalized":"no","model":"m3","valid":true}]})
    )
    .is_err());
}
#[test]
fn guard_property80() {
    let once = handle_op("normalize_answer", &json!({"content":"  Hello   World. "})).unwrap();
    let twice = handle_op("normalize_answer", &json!({"content":once["normalized"]})).unwrap();
    assert_eq!(once["normalized"], twice["normalized"]);
}
