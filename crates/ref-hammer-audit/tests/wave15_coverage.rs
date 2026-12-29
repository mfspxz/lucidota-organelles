use ref_hammer_audit::handle_op;
use serde_json::json;

#[test]
fn prompt_exact() {
    let out = handle_op(
        "prompt",
        &json!({"path": "scripts/a.py", "content": "x=1\ny=2", "max_chars": 3}),
    )
    .unwrap();
    let p = out["prompt"].as_str().unwrap();
    assert!(p.contains("RAW_GRAPH_WRITE"), "{p}");
    assert!(
        p.contains("Script path: scripts/a.py\nScript content:\n---\nx=1\n---"),
        "{p}"
    );
    assert!(!p.contains("{path}") && !p.contains("{content}"), "{p}");
    // Default truncation is 6000 chars.
    let long = "a".repeat(6001);
    let out = handle_op("prompt", &json!({"path": "scripts/a.py", "content": long})).unwrap();
    let p = out["prompt"].as_str().unwrap();
    assert!(p.contains(&"a".repeat(6000)) && !p.contains(&"a".repeat(6001)));
}

#[test]
fn parse_response_exact() {
    let fenced = handle_op(
        "parse_response",
        &json!({"text": "```json\n{\"violations\": [], \"verdict\": \"CLEAN\"}\n```"}),
    )
    .unwrap();
    assert_eq!(fenced, json!({"violations": [], "verdict": "CLEAN"}));
    let plain = handle_op(
        "parse_response",
        &json!({"text": "{\"violations\": [{\"law\": \"SLOP\", \"line\": 7, \"detail\": \"big\"}], \"verdict\": \"VIOLATIONS_FOUND\"}"}),
    )
    .unwrap();
    assert_eq!(plain["violations"][0]["law"], json!("SLOP"));
    assert_eq!(plain["verdict"], json!("VIOLATIONS_FOUND"));
    let garbage = handle_op("parse_response", &json!({"text": "not json"})).unwrap();
    assert_eq!(garbage["verdict"], json!("PARSE_ERROR"));
    assert_eq!(garbage["violations"], json!([]));
}

#[test]
fn receipt_exact() {
    let out = handle_op(
        "receipt",
        &json!({"ts": "2026-12-29T00:00:00Z", "findings": [
            {"violations": [], "verdict": "CLEAN"},
            {"violations": [
                {"law": "SLOP", "line": 1, "detail": "a"},
                {"law": "MISSING_RECEIPT", "line": null, "detail": "b"}],
             "verdict": "VIOLATIONS_FOUND"}]}),
    )
    .unwrap();
    assert_eq!(out["schema"], json!("groq_hammer_audit_v1"));
    assert_eq!(out["files_audited"], json!(2));
    assert_eq!(out["clean"], json!(1));
    assert_eq!(out["violations_total"], json!(2));
    assert_eq!(out["model"], json!("llama-3.3-70b-versatile"));
    assert_eq!(out["status"], json!("VIOLATIONS_FOUND"));
    assert_eq!(out["exit_code"], json!(4));
    let clean = handle_op(
        "receipt",
        &json!({"ts": "t", "model": "m", "findings": [{"violations": [], "verdict": "CLEAN"}]}),
    )
    .unwrap();
    assert_eq!(clean["status"], json!("PASS"));
    assert_eq!(clean["exit_code"], json!(0));
    assert_eq!(clean["model"], json!("m"));
}

#[test]
fn recent_filter_exact() {
    let out = handle_op(
        "recent_filter",
        &json!({"changed": ["scripts/b.py", "scripts/a.py", "src/c.py", "scripts/a.py", "scripts/d.txt"],
                "existing": ["scripts/a.py", "scripts/b.py", "scripts/d.txt"]}),
    )
    .unwrap();
    assert_eq!(out["targets"], json!(["scripts/a.py", "scripts/b.py"]));
    let capped = handle_op(
        "recent_filter",
        &json!({"changed": ["scripts/b.py", "scripts/a.py"],
                "existing": ["scripts/a.py", "scripts/b.py"], "max_files": 1}),
    )
    .unwrap();
    assert_eq!(capped["targets"], json!(["scripts/a.py"]));
}

#[test]
fn prompt_and_recent_malformed_rejected() {
    for bad in [
        json!({"path": "scripts/a.py", "content": "x", "max_chars": -1}),
        json!({"path": "scripts/a.py", "content": "x", "max_chars": 1.5}),
        json!({"path": "scripts/a.py", "content": "x", "max_chars": "10"}),
        json!({"path": "scripts/a.py", "content": "x", "max_chars": true}),
        json!({"path": "scripts/a.py", "content": "x", "max_chars": null}),
        json!({"path": "", "content": "x"}),
        json!({"path": 7, "content": "x"}),
        json!({"content": "x"}),
        json!({"path": "scripts/a.py"}),
    ] {
        assert!(handle_op("prompt", &bad).is_err(), "{bad}");
    }
    // A path that literally contains the content placeholder must not
    // expand into a second copy of the script body.
    let out = handle_op("prompt", &json!({"path": "{content}", "content": "SECRET"})).unwrap();
    let p = out["prompt"].as_str().unwrap();
    assert_eq!(p.matches("SECRET").count(), 1, "{p}");
    assert!(p.contains("Script path: {content}"), "{p}");
    for bad in [
        json!({"changed": ["scripts/a.py"], "existing": "scripts/a.py"}),
        json!({"changed": ["scripts/a.py"], "existing": [7]}),
        json!({"changed": ["scripts/a.py"]}),
        json!({"existing": []}),
        json!({"changed": "scripts/a.py", "existing": []}),
        json!({"changed": [], "existing": [], "max_files": -1}),
        json!({"changed": [], "existing": [], "max_files": "2"}),
        json!({"changed": [], "existing": [], "max_files": 1.5}),
    ] {
        assert!(handle_op("recent_filter", &bad).is_err(), "{bad}");
    }
}

#[test]
fn parse_and_receipt_malformed_rejected() {
    // Well-formed JSON with the wrong shape is a PARSE_ERROR, not a finding.
    for text in [
        "[1, 2]",
        "\"CLEAN\"",
        "42",
        "{\"violations\": []}",
        "{\"verdict\": \"CLEAN\"}",
        "{\"violations\": [], \"verdict\": \"MAYBE\"}",
        "{\"violations\": {}, \"verdict\": \"CLEAN\"}",
        "{\"violations\": [{\"law\": \"STYLE\", \"line\": 1, \"detail\": \"x\"}], \"verdict\": \"VIOLATIONS_FOUND\"}",
        "{\"violations\": [{\"law\": \"SLOP\", \"line\": 1.5, \"detail\": \"x\"}], \"verdict\": \"VIOLATIONS_FOUND\"}",
        "{\"violations\": [{\"law\": \"SLOP\", \"line\": 1}], \"verdict\": \"VIOLATIONS_FOUND\"}",
        "{\"violations\": [{\"law\": \"SLOP\", \"line\": 1, \"detail\": \"x\"}], \"verdict\": \"CLEAN\"}",
    ] {
        let out = handle_op("parse_response", &json!({"text": text})).unwrap();
        assert_eq!(out["verdict"], json!("PARSE_ERROR"), "{text}");
        assert_eq!(out["violations"], json!([]), "{text}");
    }
    for bad in [
        json!({"ts": "t", "findings": [7]}),
        json!({"ts": "t", "findings": [{"verdict": "CLEAN"}]}),
        json!({"ts": "t", "findings": [{"violations": {}, "verdict": "CLEAN"}]}),
        // A parse failure must never aggregate into PASS.
        json!({"ts": "t", "findings": [{"violations": [], "verdict": "PARSE_ERROR"}]}),
        json!({"ts": "t", "findings": [{"violations": [
            {"law": "SLOP", "line": 1, "detail": "x"}], "verdict": "CLEAN"}]}),
        json!({"ts": "t", "findings": [{"violations": [], "verdict": "VIOLATIONS_FOUND"}]}),
        json!({"ts": "t", "findings": [{"violations": [], "verdict": "MAYBE"}]}),
        json!({"findings": []}),
        json!({"ts": null, "findings": []}),
        json!({"ts": "t", "model": 7, "findings": []}),
        json!({"ts": "t", "model": "", "findings": []}),
        json!({"ts": "t", "findings": {}}),
    ] {
        assert!(handle_op("receipt", &bad).is_err(), "{bad}");
    }
    assert!(handle_op("nope", &json!({})).is_err());
}
