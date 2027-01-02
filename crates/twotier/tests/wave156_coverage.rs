//! Wave156 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
use serde_json::json;
use twotier::organelle::{handle_op, manifest};
fn msg(op: &str, v: &serde_json::Value) -> String {
    handle_op(op, v).unwrap_err().message
}
fn has(m: &str, a: &str, b: &str) {
    assert!(m.contains(a) && m.contains(b), "{m}");
}

#[test]
fn valid_semantics_preserved_wave156() {
    let o = handle_op("route", &json!({"task_class": "reasoning"})).unwrap();
    assert_eq!(o["tier"], "thinking");
    let o = handle_op("route", &json!({"task_class": "retrieval"})).unwrap();
    assert_eq!(o["tier"], "fast");
    // Declared flags still route; case/whitespace tolerant class (pinned).
    let o = handle_op("route", &json!({"task_class": " Reasoning "})).unwrap();
    assert_eq!(o["tier"], "thinking");
    let o = handle_op("escalate", &json!({"status": "error"})).unwrap();
    assert_eq!(o["decision"], "escalate");
    let o = handle_op("escalate", &json!({"status": "success", "confidence": 0.9})).unwrap();
    assert_eq!(o["decision"], "stay");
    // Absent confidence is unreported, not low (pinned).
    let o = handle_op("escalate", &json!({"status": "success"})).unwrap();
    assert_eq!(o["decision"], "stay");
    let o = handle_op(
        "brief",
        &json!({"original_brief": "do the thing", "reason": "execution_failure"}),
    )
    .unwrap();
    assert!(o["brief"].as_str().unwrap().starts_with("do the thing"));
}

#[test]
fn extended_invisibles_echo_and_rejection() {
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
    // Unknown fields were silently ignored; echo must be sanitized.
    let mut v = json!({"task_class": "retrieval"});
    v.as_object_mut()
        .unwrap()
        .insert("bogus\u{e0100}".into(), json!(1));
    let m = msg("route", &v);
    assert!(!m.contains('\u{e0100}') && m.contains("bogus"), "{m}");
    // Identity strings carrying extended invisibles are rejected.
    has(
        &msg("route", &json!({"task_class": "retrieval\u{e0100}"})),
        "task_class",
        "invisible",
    );
    has(
        &msg("escalate", &json!({"status": "error\u{3164}"})),
        "status",
        "invisible",
    );
}

#[test]
fn missing_null_mistyped_distinct() {
    // Present-but-mistyped was silently defaulted (bool/string/number).
    has(
        &msg("route", &json!({"task_class": null})),
        "task_class",
        "null",
    );
    has(
        &msg("route", &json!({"task_class": 1})),
        "task_class",
        "number",
    );
    has(
        &msg("route", &json!({"multi_step_reasoning": "yes"})),
        "multi_step_reasoning",
        "string",
    );
    has(
        &msg("route", &json!({"adversarial_verification": null})),
        "adversarial_verification",
        "null",
    );
    has(&msg("escalate", &json!({"status": null})), "status", "null");
    has(
        &msg("escalate", &json!({"confidence": null})),
        "confidence",
        "null",
    );
    has(
        &msg("escalate", &json!({"confidence": "high"})),
        "confidence",
        "string",
    );
    has(
        &msg("escalate", &json!({"verifier": 1})),
        "verifier",
        "number",
    );
    has(
        &msg("escalate", &json!({"failure_note": true})),
        "failure_note",
        "boolean",
    );
    has(
        &msg("brief", &json!({"reason": "clean_pass"})),
        "original_brief",
        "missing",
    );
    has(
        &msg(
            "brief",
            &json!({"original_brief": null, "reason": "clean_pass"}),
        ),
        "original_brief",
        "null",
    );
    has(
        &msg("brief", &json!({"original_brief": "x"})),
        "reason",
        "missing",
    );
    has(
        &msg("brief", &json!({"original_brief": "x", "reason": null})),
        "reason",
        "null",
    );
}

#[test]
fn non_object_and_core_budget_wrap() {
    for (v, word) in [
        (json!([]), "array"),
        (json!(null), "null"),
        (json!("x"), "string"),
        (json!(1), "number"),
        (json!(true), "boolean"),
    ] {
        let e = handle_op("route", &v).unwrap_err();
        assert!(
            e.message.contains("object") && e.message.contains(word),
            "{word}: {}",
            e.message
        );
    }
    // Core defect: escalation_depth/max_escalations were cast u64->u32,
    // so 2^32 wrapped to 0 and bypassed the escalation budget entirely.
    has(
        &msg(
            "escalate",
            &json!({"status": "error", "escalation_depth": 4294967296u64}),
        ),
        "escalation_depth",
        "4294967295",
    );
    has(
        &msg(
            "escalate",
            &json!({"status": "error", "max_escalations": 4294967296u64}),
        ),
        "max_escalations",
        "4294967295",
    );
    has(
        &msg(
            "escalate",
            &json!({"status": "success", "escalation_depth": -1}),
        ),
        "escalation_depth",
        "integer",
    );
    // Confidence/threshold outside [0,1] were accepted as policy.
    has(
        &msg("escalate", &json!({"status": "success", "confidence": 1.5})),
        "confidence",
        "[0,1]",
    );
    has(
        &msg(
            "escalate",
            &json!({"status": "success", "confidence": -0.1}),
        ),
        "confidence",
        "[0,1]",
    );
    has(
        &msg(
            "escalate",
            &json!({"status": "success", "confidence_threshold": 2}),
        ),
        "confidence_threshold",
        "[0,1]",
    );
}

#[test]
fn manifest_mutation_and_schema_declared() {
    let m = serde_json::to_value(manifest()).unwrap();
    for c in m["contracts"].as_array().unwrap() {
        assert_eq!(c["mutation_class"], json!("read_only"), "{c}");
        assert_eq!(
            c["input_schema"]["additionalProperties"],
            json!(false),
            "{c}"
        );
        assert!(c["input_schema"]["properties"].is_object(), "{c}");
    }
    let s = m.to_string();
    for needle in ["invisible", "missing", "4294967295", "confidence"] {
        assert!(s.contains(needle), "missing {needle}: {s}");
    }
}

#[test]
fn closed_schemas_and_unknown_fields_rejected() {
    // No CLI surface exists (membrane adapter is the surface) — the
    // duplicate/unknown-field strictness lands on handle_op instead:
    // every op rejects unknown fields rather than ignoring them.
    for (op, v) in [
        ("route", json!({"task_class": "retrieval", "bogus": 1})),
        ("escalate", json!({"status": "error", "bogus": 1})),
        (
            "brief",
            json!({"original_brief": "x", "reason": "clean_pass", "bogus": 1}),
        ),
    ] {
        has(&msg(op, &v), "unknown field", "bogus");
    }
    // Enum fields name the bad value, sanitized.
    has(
        &msg("escalate", &json!({"status": "bogus"})),
        "status",
        "bogus",
    );
    has(
        &msg("escalate", &json!({"verifier": "bogus"})),
        "verifier",
        "bogus",
    );
    has(
        &msg("brief", &json!({"original_brief": "x", "reason": "bogus"})),
        "reason",
        "bogus",
    );
}
