use cute_city_validator::organelle::{handle_op, manifest};
use cute_city_validator::{canonical_json, validate};
use organelle_manifest::MutationClass;
use serde_json::json;

#[test]
fn valid_dataset_and_canonical_preserved() {
    assert!(validate(&json!({})).is_empty());
    assert_eq!(
        canonical_json(&json!({"b": 1, "a": [true, null]})),
        "{\"a\":[true,null],\"b\":1}"
    );
    let o = handle_op("validate", &json!({"dataset": {}})).unwrap();
    assert_eq!(o["valid"], json!(true));
}

#[test]
fn manifest_read_only_and_schemas_typed() {
    let m = manifest();
    for c in &m.contracts {
        assert_eq!(c.mutation_class, Some(MutationClass::ReadOnly), "{}", c.op);
    }
    let v = m.contracts.iter().find(|c| c.op == "validate").unwrap();
    assert_eq!(
        v.input_schema["properties"]["dataset"]["type"],
        json!("object"),
        "dataset schema untyped"
    );
    let r = m
        .contracts
        .iter()
        .find(|c| c.op == "receipt_digest")
        .unwrap();
    let receipt = &r.input_schema["properties"]["receipt"];
    assert_eq!(receipt["type"], json!("object"));
    assert_eq!(receipt["additionalProperties"], json!(false));
    assert!(receipt["properties"]["issued_by"].is_object());
}

#[test]
fn violation_echoes_bounded_and_extended_invisibles_sanitized() {
    let long = format!("{}\u{fe0f}\u{3164}\n", "x".repeat(5000));
    let ds = json!({
        "memberships": [
            {"id": long, "person": long, "organization": "o1", "status": "active"},
            {"id": long, "person": long, "organization": "o1", "status": "active"}
        ],
        "capabilities": [{"id": long, "holder_person": long, "holder_org": long}]
    });
    let v = validate(&ds);
    assert!(!v.is_empty());
    for s in &v {
        assert!(s.len() <= 400, "violation {} chars: {s}", s.len());
        assert!(!s.contains('\u{fe0f}') && !s.contains('\u{3164}'));
    }
}

#[test]
fn mistyped_depends_on_and_parent_place_reported_not_ignored() {
    // depends_on as a bare string was silently treated as no deps,
    // so the a<->b cycle validated clean.
    let ds = json!({
        "work_orders": [
            {"id": "a", "depends_on": "b"},
            {"id": "b", "depends_on": ["a"]}
        ],
        "places": [{"id": "p1", "parent_place": ["p2"]}]
    });
    let v = validate(&ds);
    assert!(
        v.iter()
            .any(|s| s.contains("DATASET_MALFORMED") && s.contains("depends_on")),
        "{v:?}"
    );
    assert!(
        v.iter()
            .any(|s| s.contains("DATASET_MALFORMED") && s.contains("parent_place")),
        "{v:?}"
    );
}

#[test]
fn multiple_genesis_receipt_chains_flagged() {
    let receipt = |id: &str| {
        json!({
            "id": id, "kind": "proof", "subject_work_order": null,
            "subject_project": null, "subject_artifact": null,
            "issued_by": "p1", "issued_at": "2026-12-29T00:00:00.000000Z",
            "detail": {}, "prev_receipt": null,
            "signature": "00".repeat(64)
        })
    };
    let ds = json!({
        "receipts": [receipt("r1"), receipt("r2")],
        "receipt_keys": {}
    });
    let v = validate(&ds);
    assert!(
        v.iter()
            .any(|s| s.contains("RECEIPT_CHAIN") && s.contains("genesis")),
        "two genesis receipts formed two chains silently: {v:?}"
    );
}

#[test]
fn integral_float_quantity_and_party_size_accepted() {
    // JSON Schema integers include 2.0; the handler called them
    // malformed and skipped the overbooking check entirely.
    let ds = json!({
        "resources": [{"id": "res1", "quantity": 1.0}],
        "schedules": [{"id": "s1", "starts_at": "2026-12-29T10:00:00Z",
                       "ends_at": "2026-12-29T11:00:00Z"}],
        "reservations": [{
            "id": "rv1", "status": "confirmed", "target_resource": "res1",
            "holder_person": "p1", "schedule": "s1", "party_size": 2.0
        }]
    });
    let v = validate(&ds);
    assert!(
        !v.iter().any(|s| s.contains("MALFORMED")),
        "integral floats called malformed: {v:?}"
    );
    assert!(
        v.iter().any(|s| s.contains("RESOURCE_OVERBOOKED")),
        "overbooking check skipped: {v:?}"
    );
}
