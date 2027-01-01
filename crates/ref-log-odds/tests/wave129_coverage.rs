//! Wave129 coverage: guard + defect fixes (HOLD Jan1).
use ref_log_odds::{combine, convert, handle_op, manifest};
use serde_json::json;

#[test]
fn guard_exact_combine_and_convert() {
    let o = combine(&json!({"prior_prob": 0.5, "evidence": [
        {"name": "a", "likelihood_ratio": 9.0}]}))
    .unwrap();
    assert!((o["posterior_prob"].as_f64().unwrap() - 0.9).abs() < 1e-12);
    assert!((o["posterior_log_odds"].as_f64().unwrap() - 2.1972245773362196).abs() < 1e-12);
    let c = convert(&json!({"prob": 0.9})).unwrap();
    assert!((c["odds"].as_f64().unwrap() - 9.0).abs() < 1e-12);
}

#[test]
fn missing_mistyped_null_distinct() {
    let missing =
        combine(&json!({"evidence": [{"name": "a", "likelihood_ratio": 2.0}]})).unwrap_err();
    let null =
        combine(&json!({"prior_prob": null, "evidence": [{"name": "a", "likelihood_ratio": 2.0}]}))
            .unwrap_err();
    let mistyped = combine(
        &json!({"prior_prob": "0.5", "evidence": [{"name": "a", "likelihood_ratio": 2.0}]}),
    )
    .unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = combine(&json!({"prior_prob": 0.5})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e =
        combine(&json!({"prior_prob": 0.5, "evidence": [{"likelihood_ratio": 2.0}]})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e =
        combine(&json!({"prior_prob": 0.5, "evidence": [{"name": 42, "likelihood_ratio": 2.0}]}))
            .unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
    let e = combine(&json!({"prior_prob": 0.5, "evidence": [
        {"name": "a", "sensitivity": 0.9, "false_positive_rate": 0.1}]}))
    .unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = combine(&json!({"prior_prob": 0.5, "evidence": [
        {"name": "a", "sensitivity": 0.9, "false_positive_rate": 0.1, "observed": "yes"}]}))
    .unwrap_err();
    assert!(e.message.contains("string"), "{}", e.message);
}

#[test]
fn extended_invisible_echo_and_name_identity() {
    let op = format!(
        "x\u{fe0f}\u{e0041}\u{3164}\u{034f}\u{2800}\u{115f}\u{ffa0}\u{e0100}{}",
        "y".repeat(100)
    );
    let e = handle_op(&op, &json!({})).unwrap_err();
    for c in [
        '\u{fe0f}',
        '\u{e0041}',
        '\u{3164}',
        '\u{034f}',
        '\u{2800}',
        '\u{115f}',
        '\u{ffa0}',
        '\u{e0100}',
    ] {
        assert!(!e.message.contains(c), "echo leaked U+{:04X}", c as u32);
    }
    assert!(
        e.message.contains('\u{2026}'),
        "truncation unmarked: {}",
        e.message
    );
    for name in [
        "a\u{fe0f}b",
        "a\u{e0041}b",
        "a\u{3164}b",
        "a\u{2800}b",
        "a\u{e0100}b",
    ] {
        assert!(
            combine(&json!({"prior_prob": 0.5, "evidence": [
                {"name": name, "likelihood_ratio": 2.0}]}))
            .is_err(),
            "invisible evidence name accepted: {name:?}"
        );
    }
}

#[test]
fn manifest_contracts_declare_read_only() {
    for c in &manifest().contracts {
        assert_eq!(
            c.mutation_class,
            Some(organelle_manifest::MutationClass::ReadOnly),
            "contract {} mutation_class undeclared",
            c.op
        );
    }
}

#[test]
fn schema_bounds_declare_exclusivity_like_handler() {
    // Validator subset refuses exclusiveMinimum/exclusiveMaximum, so
    // exclusivity is declared via description the handler enforces;
    // supported minimum/maximum bounds stay.
    let m = manifest();
    let combine_s = &m.contracts[0].input_schema;
    for (path, v) in [
        ("prior_prob", &combine_s["properties"]["prior_prob"]),
        ("prob", &m.contracts[1].input_schema["properties"]["prob"]),
    ] {
        assert_eq!(v["minimum"], 0, "{path}: {v}");
        assert_eq!(v["maximum"], 1, "{path}: {v}");
        assert!(
            v["description"]
                .as_str()
                .unwrap_or("")
                .contains("exclusive"),
            "{path} schema silent on endpoint rejection: {v}"
        );
    }
    let items = &combine_s["properties"]["evidence"]["items"]["properties"];
    assert!(
        items["likelihood_ratio"]["description"]
            .as_str()
            .unwrap_or("")
            .contains(">0"),
        "LR schema silent on positivity: {items}"
    );
    for k in ["sensitivity", "false_positive_rate"] {
        assert!(
            items[k]["description"]
                .as_str()
                .unwrap_or("")
                .contains("exclusive"),
            "{k} schema silent on endpoint rejection: {items}"
        );
    }
}

#[test]
fn evidence_name_unicode_space_lookalikes_rejected() {
    // NBSP / ideographic space inside a name mint a lookalike identity
    // distinct from the plain-space name; duplicate detection then
    // fails to see the same evidence twice.
    for name in ["a\u{00a0}b", "a\u{3000}b", "a\u{2003}b", "a\u{202f}b"] {
        assert!(
            combine(&json!({"prior_prob": 0.5, "evidence": [
                {"name": name, "likelihood_ratio": 2.0}]}))
            .is_err(),
            "unicode-space evidence name accepted: {name:?}"
        );
    }
    // Plain internal space remains a legitimate name.
    assert!(combine(&json!({"prior_prob": 0.5, "evidence": [
        {"name": "a b", "likelihood_ratio": 2.0}]}))
    .is_ok());
}
