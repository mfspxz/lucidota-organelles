use cute_city_validator::organelle::{handle_op, manifest};
use cute_city_validator::*;
use serde_json::json;

#[test]
fn valid_dataset_and_canonical_preserved_wave163() {
    let ds = json!({
        "memberships": [{"id": "m1", "person": "p1", "organization": "o1",
                         "role": "owner", "status": "active"}],
        "organizations": [{"id": "o1", "status": "active"}],
        "work_orders": [{"id": "w1", "state": "done"}],
        "evidence": [{"id": "e1", "verdict": "proven", "artifact": "a1",
                      "supports_work_order": "w1"}]
    });
    assert_eq!(validate(&ds), Vec::<String>::new());
    assert_eq!(
        canonical_json(&json!({"b": 1, "a": [true, null]})),
        "{\"a\":[true,null],\"b\":1}"
    );
}

#[test]
fn extended_invisible_echoes_masked() {
    let desc = manifest().description;
    assert!(
        desc.contains("strict"),
        "manifest must declare strict handling: {desc}"
    );
    let ds = json!({"bogus\u{e0100}table": []});
    let v = validate(&ds);
    assert!(!v.is_empty());
    assert!(
        v.iter().all(|s| !s.contains('\u{e0100}')),
        "violation leaked U+E0100: {v:?}"
    );
    let e = handle_op("validate\u{e0100}", &json!({})).unwrap_err();
    assert!(!e.to_string().contains('\u{e0100}'), "op echo leaked: {e}");
    let e = handle_op("validate", &json!({"dataset": {}, "x\u{e01ef}": 1})).unwrap_err();
    assert!(
        !e.to_string().contains('\u{e01ef}'),
        "field echo leaked: {e}"
    );
}

#[test]
fn unknown_or_invalid_evidence_never_proves_done() {
    for verdict in ["unknown", "disproven", "maybe", "PROVEN"] {
        let ds = json!({
            "work_orders": [{"id": "w1", "state": "done"}],
            "evidence": [{"id": "e1", "verdict": verdict, "artifact": "a1",
                          "supports_work_order": "w1"}]
        });
        let v = check_workorder_done_requires_proof(&ds);
        assert!(
            v.iter()
                .any(|s| s.contains("WORKORDER_DONE_REQUIRES_PROOF")),
            "verdict {verdict:?} proved done: {v:?}"
        );
    }
    // Missing verdict likewise.
    let ds = json!({
        "work_orders": [{"id": "w1", "state": "done"}],
        "evidence": [{"id": "e1", "artifact": "a1", "supports_work_order": "w1"}]
    });
    assert!(!check_workorder_done_requires_proof(&ds).is_empty());
}

#[test]
fn blank_or_invisible_identities_do_not_count() {
    // Capability holder whitespace/invisible-only is no holder.
    let ds = json!({"capabilities": [{"id": "c1", "holder_person": " \u{e0100}"}]});
    assert!(!check_capability_exactly_one_holder(&ds).is_empty());
    // Reservation target/holder blank.
    let ds = json!({"reservations": [{"id": "r1", "target_place": "  ",
                                      "holder_person": "\u{200b}"}]});
    assert_eq!(
        check_reservation_exactly_one_target_and_holder(&ds).len(),
        2
    );
    // Evidence source blank.
    let ds = json!({"evidence": [{"id": "e1", "verdict": "proven",
                                  "artifact": " \u{e0100}"}]});
    assert!(check_evidence_ternary_and_sourced(&ds)
        .iter()
        .any(|s| s.contains("EVIDENCE_REQUIRES_SOURCE")));
    // Active membership with null person/org; owner with null person.
    let ds = json!({
        "memberships": [{"id": "m1", "person": null, "organization": "o1",
                         "role": "owner", "status": "active"}],
        "organizations": [{"id": "o1", "status": "active"}]
    });
    assert!(
        !check_organization_last_owner(&ds).is_empty(),
        "null-person owner satisfied last-owner"
    );
}

#[test]
fn missing_null_mistyped_unknown_distinct_with_shapes() {
    let cases: Vec<(serde_json::Value, &str)> = vec![
        (json!({}), "missing field \"dataset\""),
        (
            json!({"dataset": {}, "bogus": [1]}),
            "unknown field \"bogus\" (array)",
        ),
        (json!([1]), "input must be object, got array"),
        (json!(null), "input must be object, got null"),
    ];
    for (input, want) in cases {
        let e = handle_op("validate", &input).unwrap_err();
        assert!(e.to_string().contains(want), "want {want:?} in {e}");
    }
    // Present null/mistyped dataset: verdict, shape named.
    for (ds, shape) in [(json!(null), "null"), (json!([]), "array")] {
        let o = handle_op("validate", &json!({"dataset": ds})).unwrap();
        assert_eq!(o["valid"], json!(false));
        assert!(
            o["errors"].to_string().contains(&format!("got {shape}")),
            "{o}"
        );
    }
    let e = handle_op("receipt_digest", &json!({"receipt": null})).unwrap_err();
    assert!(e.to_string().contains("null field \"receipt\""), "{e}");
    let e = handle_op("canonical_json", &json!({})).unwrap_err();
    assert!(e.to_string().contains("missing field \"value\""), "{e}");
    // canonical_json value may legitimately be null.
    assert!(handle_op("canonical_json", &json!({"value": null})).is_ok());
}

#[test]
fn canonical_json_deep_nesting_does_not_overflow() {
    let mut v = json!(1);
    for _ in 0..10_000 {
        v = serde_json::Value::Array(vec![v]);
    }
    let s = canonical_json(&v);
    assert_eq!(s.len(), 20_001);
    assert!(s.starts_with("[[[["));
    std::mem::forget(v); // Value drop is recursive; not under test
}
