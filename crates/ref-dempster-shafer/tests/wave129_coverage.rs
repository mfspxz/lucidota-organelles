//! Wave129 coverage: guard + defect fixes (HOLD Jan1).
use ref_dempster_shafer::{handle_op, manifest};
use serde_json::json;

fn run(s: serde_json::Value) -> Result<serde_json::Value, organelle_host::OrganelleError> {
    handle_op("combine", &s)
}

#[test]
fn guard_masses_belief_plausibility_pignistic_reconcile() {
    let o = run(json!({"frame": ["A", "B", "C"], "sources": [
        {"A,B": 0.8, "C": 0.2}, {"A": 0.5, "theta": 0.5}]}))
    .unwrap();
    let total: f64 = o["masses"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((total - 1.0).abs() < 1e-12, "masses sum {total}");
    let pig: f64 = o["pignistic"]
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_f64().unwrap())
        .sum();
    assert!((pig - 1.0).abs() < 1e-12, "pignistic sum {pig}");
    for h in ["A", "B", "C"] {
        assert!(o["belief"][h].as_f64().unwrap() <= o["plausibility"][h].as_f64().unwrap());
        assert!(o["plausibility"][h].as_f64().unwrap() <= 1.0);
    }
}

#[test]
fn missing_mistyped_null_distinct() {
    let missing = run(json!({"sources": [{"A": 1.0}]})).unwrap_err();
    let null = run(json!({"frame": null, "sources": [{"A": 1.0}]})).unwrap_err();
    let mistyped = run(json!({"frame": "AB", "sources": [{"A": 1.0}]})).unwrap_err();
    assert!(missing.message.contains("missing"), "{}", missing.message);
    assert!(null.message.contains("null"), "{}", null.message);
    assert!(mistyped.message.contains("string"), "{}", mistyped.message);
    let e = run(json!({"frame": ["A", "B"]})).unwrap_err();
    assert!(e.message.contains("missing"), "{}", e.message);
    let e = run(json!({"frame": ["A", "B"], "sources": null})).unwrap_err();
    assert!(e.message.contains("null"), "{}", e.message);
    let e = run(json!({"frame": ["A", 42], "sources": [{"A": 1.0}]})).unwrap_err();
    assert!(e.message.contains("number"), "{}", e.message);
    let e = run(json!({"frame": ["A", "B"], "sources": [{"A": "1"}]})).unwrap_err();
    assert!(e.message.contains("string"), "{}", e.message);
}

#[test]
fn extended_invisible_echo_and_frame_identity() {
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
        "A\u{fe0f}",
        "A\u{e0041}",
        "A\u{3164}",
        "A\u{2800}",
        "A\u{e0100}",
        "A\u{00a0}B",
    ] {
        assert!(
            run(json!({"frame": [name, "B"], "sources": [{"B": 1.0}]})).is_err(),
            "invisible/unicode-space frame name accepted: {name:?}"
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
fn schema_frame_unique_and_focal_bounded() {
    // Validator subset refuses uniqueItems/maxProperties, so both
    // constraints are declared via descriptions the handler enforces.
    let s = &manifest().contracts[0].input_schema;
    assert!(
        s["properties"]["frame"]["description"]
            .as_str()
            .unwrap_or("")
            .contains("unique"),
        "frame uniqueness absent from schema: {s}"
    );
    assert!(
        s["properties"]["sources"]["items"]["description"]
            .as_str()
            .unwrap_or("")
            .contains("512"),
        "focal-element cap absent from schema: {s}"
    );
}

#[test]
fn near_total_conflict_below_old_threshold_still_combines() {
    // K = 1 - 5e-13: Dempster's rule is defined (only K = 1 exactly is
    // not) and the non-conflict mass normalizes exactly to A = 1, but
    // the 1 - 1e-12 gate rejected it as "total conflict".
    let o = run(json!({"frame": ["A", "B"], "sources": [
        {"A": 1.0},
        {"B": 1.0 - 5e-13, "A": 5e-13}
    ]}))
    .unwrap();
    assert!(
        (o["masses"]["A"].as_f64().unwrap() - 1.0).abs() < 1e-12,
        "{o}"
    );
    assert!(
        (o["conflict"][0].as_f64().unwrap() - (1.0 - 5e-13)).abs() < 1e-15,
        "{o}"
    );
    // Exact total conflict still rejects.
    assert!(run(json!({"frame": ["A", "B"], "sources": [{"A": 1.0}, {"B": 1.0}]})).is_err());
}
