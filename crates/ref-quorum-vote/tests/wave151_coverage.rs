//! Wave151 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_quorum_vote::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-quorum-vote"))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().unwrap();
    let _ = writer.join();
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}
fn invisible_echo(good_op: &str, good: serde_json::Value) {
    let bad = format!("x\u{e0100}\u{3164}\u{2800}{}", "y".repeat(100));
    let e = handle_op(&bad, &json!({})).unwrap_err();
    assert!(
        !e.message.contains('\u{e0100}')
            && !e.message.contains('\u{3164}')
            && !e.message.contains('\u{2800}'),
        "leaked {:?}",
        e.message
    );
    assert!(e.message.contains('\u{2026}'), "no marker {}", e.message);
    assert!(e.message.contains("unknown op"), "{}", e.message);
    let mut v = good.clone();
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg(good_op, &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
}
fn non_object(op: &str) {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op(op, &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
}
fn manifest_check(needles: &[&str]) {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
    let s = m.to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn dup_check(valid: &str, dup_input: &str) {
    let p = [
        "{\"op\":\"",
        valid,
        "\",\"\\u006fp\":\"",
        valid,
        "\",\"input\":{}}",
    ]
    .concat();
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
    let (ok, _o, err) = run_bin(dup_input.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}

fn valid() -> serde_json::Value {
    json!({"type":"verdict","votes":[
        {"vote":"AUTHORIZED","valid":true,"model":"m1"},
        {"vote":"AUTHORIZED","valid":true,"model":"m2"},
        {"vote":"DENIED","valid":true,"model":"m3"}]})
}
#[test]
fn valid_semantics_preserved_wave151() {
    let v = handle_op("tally", &valid()).unwrap();
    assert_eq!(v["verdict"], json!("AUTHORIZED"));
    assert_eq!(
        handle_op("slug", &json!({"model":"OpenAI/GPT-OSS 20B!"})).unwrap()["slug"],
        json!("openai-gpt-oss-20b")
    );
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    invisible_echo("tally", valid());
    for bad in ["a\u{e0100}", "a\u{3164}", "a\u{2800}"] {
        let mut v = valid();
        v["votes"][0]["model"] = json!(bad);
        assert!(handle_op("tally", &v).is_err(), "{bad:?} model accepted");
        assert!(
            handle_op(
                "job_spec",
                &json!({"ballot_id":"b1","voter":bad,"prompt":"p"})
            )
            .is_err(),
            "{bad:?} voter accepted"
        );
        assert!(
            handle_op(
                "job_spec",
                &json!({"ballot_id":bad,"voter":"m1","prompt":"p"})
            )
            .is_err(),
            "{bad:?} ballot_id accepted"
        );
    }
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("tally", &json!({"votes":[]})), "type", "missing");
    has(
        &msg("tally", &json!({"type":null,"votes":[]})),
        "type",
        "null",
    );
    has(
        &msg("tally", &json!({"type":"verdict"})),
        "votes",
        "missing",
    );
    has(
        &msg("tally", &json!({"type":"verdict","votes":null})),
        "votes",
        "null",
    );
    has(
        &msg("tally", &json!({"type":"verdict","votes":[null]})),
        "votes[0]",
        "null",
    );
    has(
        &msg(
            "tally",
            &json!({"type":"verdict","votes":[{"vote":"AUTHORIZED"}]}),
        ),
        "votes[0].valid",
        "missing",
    );
    has(
        &msg(
            "tally",
            &json!({"type":"verdict","votes":[{"vote":"AUTHORIZED","valid":null}]}),
        ),
        "votes[0].valid",
        "null",
    );
    has(
        &msg(
            "tally",
            &json!({"type":"verdict","votes":[{"vote":null,"valid":true}]}),
        ),
        "votes[0].vote",
        "null",
    );
    has(&msg("slug", &json!({})), "model", "missing");
    has(&msg("slug", &json!({"model":null})), "model", "null");
    has(
        &msg("ballot", &json!({"type":"verdict"})),
        "text",
        "missing",
    );
    has(
        &msg("ballot", &json!({"type":"verdict","text":null})),
        "text",
        "null",
    );
    has(
        &msg(
            "ballot",
            &json!({"type":"verdict","text":"p","now_epoch":null}),
        ),
        "now_epoch",
        "null",
    );
    has(
        &msg("job_spec", &json!({"ballot_id":"b1","prompt":"p"})),
        "voter",
        "missing",
    );
    has(
        &msg("job_output", &json!({"response":{}})),
        "status",
        "missing",
    );
    has(
        &msg("job_output", &json!({"status":200})),
        "response",
        "missing",
    );
}
#[test]
fn non_object_and_core_empty_slug_voter() {
    non_object("tally");
    // Symbol-only voter slugified to "" so every such voter shared one
    // idempotency key.
    has(
        &msg(
            "job_spec",
            &json!({"ballot_id":"b1","voter":"!!!","prompt":"p"}),
        ),
        "voter",
        "slug",
    );
    let v = handle_op(
        "job_spec",
        &json!({"ballot_id":"b1","voter":"a/b","prompt":"p"}),
    )
    .unwrap();
    assert_eq!(v["idempotency_key"], json!("ballot_b1_a-b"));
}
#[test]
fn manifest_mutation_and_schema_declared() {
    manifest_check(&[
        "votes capped 100000",
        "model non-blank unpadded <=4096 no invisible/control",
        "voter slug non-empty",
        "quorum is floor(n/2)+1",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    dup_check(
        "slug",
        r#"{"op":"slug","input":{"model":"a/b","model":"a/b"}}"#,
    );
}
