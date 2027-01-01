//! Wave144 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use ref_hammer_audit::{handle_op, manifest};
use serde_json::json;
fn run_bin(input: &[u8]) -> (bool, String, String) {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_ref-hammer-audit"))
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
fn shape_named(op: &str) {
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
fn manifest_readonly() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
    }
}
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn echo_masked() {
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
}
fn schema_needles(needles: &[&str]) {
    manifest_readonly();
    let s = serde_json::to_value(manifest()).unwrap().to_string();
    for needle in needles {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}
fn cli_dup(op: &str, input: &str) {
    let p = format!("{{\"op\":\"{op}\",\"\\u006fp\":\"{op}\",\"input\":{input}}}");
    let (ok, _o, err) = run_bin(p.as_bytes());
    assert!(!ok && err.contains("duplicate"), "{err}");
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave144() {
    let o = handle_op("prompt", &json!({"path":"scripts/a.py","content":"x=1"})).unwrap();
    assert!(o["prompt"].as_str().unwrap().contains("scripts/a.py"));
    let o = handle_op(
        "parse_response",
        &json!({"text":"{\"violations\":[],\"verdict\":\"CLEAN\"}"}),
    )
    .unwrap();
    assert_eq!(o["verdict"], json!("CLEAN"));
    let o = handle_op(
        "receipt",
        &json!({"findings":[{"violations":[],"verdict":"CLEAN"}],"ts":"2027-01-01"}),
    )
    .unwrap();
    assert_eq!(o["status"], json!("PASS"));
    let o = handle_op("recent_filter", &json!({"changed":["scripts/b.py","scripts/a.py"],"existing":["scripts/a.py","scripts/b.py"]})).unwrap();
    assert_eq!(o["targets"], json!(["scripts/a.py", "scripts/b.py"]));
}
#[test]
fn extended_invisibles_echo_and_identity() {
    echo_masked();
    let m = msg(
        "prompt",
        &json!({"path":"scripts/a.py","content":"x","bogus\u{e0100}":1}),
    );
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    assert!(handle_op(
        "prompt",
        &json!({"path":"scripts/a\u{e0100}.py","content":"x"})
    )
    .is_err());
    assert!(handle_op("receipt", &json!({"findings":[],"ts":"2027\u{3164}"})).is_err());
    assert!(handle_op(
        "receipt",
        &json!({"findings":[],"ts":"t","model":"m\u{2800}"})
    )
    .is_err());
    assert!(handle_op(
        "recent_filter",
        &json!({"changed":["scripts/a\u{e0100}.py"],"existing":[]})
    )
    .is_err());
    // Invisible-laden detail was echoed into receipts verbatim.
    let o = handle_op("parse_response", &json!({"text":"{\"violations\":[{\"law\":\"SLOP\",\"line\":1,\"detail\":\"bad\u{e0100}\"}],\"verdict\":\"VIOLATIONS_FOUND\"}"})).unwrap();
    assert_eq!(o["verdict"], json!("PARSE_ERROR"), "{o}");
}
#[test]
fn missing_null_mistyped_distinct() {
    has(&msg("prompt", &json!({"content":"x"})), "path", "missing");
    has(
        &msg("prompt", &json!({"path":null,"content":"x"})),
        "path",
        "null",
    );
    has(
        &msg("prompt", &json!({"path":"scripts/a.py","content":null})),
        "content",
        "null",
    );
    has(
        &msg(
            "prompt",
            &json!({"path":"scripts/a.py","content":"x","max_chars":"8"}),
        ),
        "max_chars",
        "string",
    );
    has(&msg("parse_response", &json!({})), "text", "missing");
    has(
        &msg("parse_response", &json!({"text":null})),
        "text",
        "null",
    );
    has(
        &msg("receipt", &json!({"findings":null,"ts":"t"})),
        "findings",
        "null",
    );
    has(
        &msg("receipt", &json!({"findings":[null],"ts":"t"})),
        "findings[0]",
        "null",
    );
    has(
        &msg(
            "receipt",
            &json!({"findings":[{"verdict":"CLEAN"}],"ts":"t"}),
        ),
        "violations",
        "missing",
    );
    has(
        &msg(
            "receipt",
            &json!({"findings":[{"violations":[],"verdict":null}],"ts":"t"}),
        ),
        "verdict",
        "null",
    );
    has(
        &msg(
            "receipt",
            &json!({"findings":[{"violations":[{"line":1,"detail":"d"}],"verdict":"VIOLATIONS_FOUND"}],"ts":"t"}),
        ),
        "law",
        "missing",
    );
    has(
        &msg(
            "receipt",
            &json!({"findings":[{"violations":[{"law":"SLOP","line":"1","detail":"d"}],"verdict":"VIOLATIONS_FOUND"}],"ts":"t"}),
        ),
        "line",
        "string",
    );
    has(
        &msg("receipt", &json!({"findings":[],"ts":null})),
        "ts",
        "null",
    );
    has(
        &msg("receipt", &json!({"findings":[],"ts":"t","model":null})),
        "model",
        "null",
    );
    has(
        &msg("recent_filter", &json!({"changed":[null],"existing":[]})),
        "changed[0]",
        "null",
    );
    has(
        &msg("recent_filter", &json!({"changed":[],"existing":"x"})),
        "existing",
        "string",
    );
    has(
        &msg(
            "recent_filter",
            &json!({"changed":[],"existing":[],"max_files":"2"}),
        ),
        "max_files",
        "string",
    );
}
#[test]
fn non_object_and_core_duplicate_response_keys() {
    shape_named("prompt");
    // Duplicate keys in the auditor response were silently last-wins:
    // a VIOLATIONS_FOUND verdict could be overwritten by CLEAN.
    let o = handle_op("parse_response", &json!({"text":"{\"violations\":[],\"verdict\":\"VIOLATIONS_FOUND\",\"verdict\":\"CLEAN\"}"})).unwrap();
    assert_eq!(o["verdict"], json!("PARSE_ERROR"), "{o}");
    assert!(o["error"].as_str().unwrap().contains("duplicate"), "{o}");
    let o = handle_op("parse_response", &json!({"text":"{\"violations\":[{\"law\":\"SLOP\",\"law\":\"SLOP\",\"line\":1,\"detail\":\"d\"}],\"verdict\":\"VIOLATIONS_FOUND\"}"})).unwrap();
    assert_eq!(o["verdict"], json!("PARSE_ERROR"), "{o}");
}
#[test]
fn manifest_mutation_and_schema_declared() {
    schema_needles(&[
        "law enum RAW_GRAPH_WRITE",
        "verdict enum CLEAN",
        "CLEAN iff no violations",
        "line integer or null",
        "detail canonical",
        "PARSE_ERROR cannot aggregate",
        "100000 total violations",
        "canonical paths",
        "sorted deduped scripts/*.py targets",
    ]);
}
#[test]
fn cli_duplicate_keys_rejected() {
    cli_dup("prompt", "{\"path\":\"scripts/a.py\",\"content\":\"x\"}");
    let (ok, _o, err) = run_bin(
        br#"{"op":"prompt","input":{"path":"scripts/a.py","path":"scripts/b.py","content":"x"}}"#,
    );
    assert!(!ok && err.contains("duplicate"), "{err}");
}
