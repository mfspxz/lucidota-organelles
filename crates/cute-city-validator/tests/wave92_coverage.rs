use cute_city_validator::organelle::handle_op;
use cute_city_validator::{canonical_json, validate};
use serde_json::json;

#[test]
fn valid_dataset_and_canonical_preserved() {
    assert!(validate(&json!({})).is_empty());
    let ds = json!({
        "work_orders": [{"id": "w1", "state": "done"}],
        "evidence": [{"id": "e1", "verdict": "proven", "artifact": "a1", "supports_work_order": "w1"}]
    });
    assert!(validate(&ds).is_empty(), "{:?}", validate(&ds));
    assert_eq!(
        canonical_json(&json!({"b": 1, "a": [true, null]})),
        "{\"a\":[true,null],\"b\":1}"
    );
}

#[test]
fn echoes_bounded_in_errors_and_violations() {
    let long = format!("{}\u{202e}\n", "x".repeat(5000));
    let e = handle_op(&long, &json!({})).unwrap_err();
    assert!(e.message.len() <= 160 && !e.message.contains('\u{202e}'));
    let e = handle_op("validate", &json!({"dataset": {}, long.clone(): 1})).unwrap_err();
    assert!(e.message.len() <= 160 && !e.message.contains('\u{202e}'));
    // Unknown-table violation echoed the whole key with control chars.
    let mut ds = serde_json::Map::new();
    ds.insert(long.clone(), json!([]));
    let v = validate(&serde_json::Value::Object(ds));
    assert_eq!(v.len(), 1);
    assert!(
        v[0].len() <= 200 && !v[0].contains('\u{202e}'),
        "{}",
        v[0].len()
    );
}

#[test]
fn proof_and_receipt_strictness() {
    // Disproven evidence counted as proof a work order was done.
    let ds = json!({
        "work_orders": [{"id": "w1", "state": "done"}],
        "evidence": [{"id": "e1", "verdict": "disproven", "artifact": "a1", "supports_work_order": "w1"}]
    });
    assert!(
        validate(&ds)
            .iter()
            .any(|s| s.contains("WORKORDER_DONE_REQUIRES_PROOF")),
        "{:?}",
        validate(&ds)
    );
    // A null-subject receipt "proved" a work order with no id.
    let ds = json!({
        "work_orders": [{"state": "done"}],
        "receipts": [{"id": "r1", "subject_work_order": null}]
    });
    assert!(
        validate(&ds)
            .iter()
            .any(|s| s.contains("WORKORDER_DONE_REQUIRES_PROOF")),
        "{:?}",
        validate(&ds)
    );
    // Duplicate signed receipt ids collapsed in the chain maps.
    let receipt = |prev: serde_json::Value| {
        json!({"id": "r1", "kind": "k", "issued_by": "p1",
               "issued_at": "2026-01-01T00:00:00.000000Z", "detail": "d",
               "prev_receipt": prev, "signature": "a".repeat(128)})
    };
    let ds = json!({"receipts": [receipt(json!(null)), receipt(json!("r1"))],
                    "receipt_keys": {"p1": "ab".repeat(32)}});
    assert!(
        validate(&ds)
            .iter()
            .any(|s| s.contains("RECEIPT_DUPLICATE_ID")),
        "{:?}",
        validate(&ds)
    );
    // Year 0000 is not a real datetime; whitespace/uppercase key hex
    // was leniently accepted as key material.
    let mut r = receipt(json!(null));
    r["issued_at"] = json!("0000-01-01T00:00:00.000000Z");
    let ds = json!({"receipts": [r], "receipt_keys": {"p1": "ab".repeat(32)}});
    assert!(
        validate(&ds)
            .iter()
            .any(|s| s.contains("RECEIPT_ISSUED_AT_NONCANONICAL")),
        "{:?}",
        validate(&ds)
    );
    let ds = json!({"receipts": [receipt(json!(null))],
                    "receipt_keys": {"p1": format!(" {} ", "AB".repeat(32))}});
    assert!(
        validate(&ds)
            .iter()
            .any(|s| s.contains("RECEIPT_KEY_UNRESOLVED")),
        "{:?}",
        validate(&ds)
    );
}

#[test]
fn overbooking_malformed_inputs_reported() {
    let base = |party: serde_json::Value, quantity: serde_json::Value| {
        json!({
            "resources": [{"id": "res1", "quantity": quantity}],
            "schedules": [{"id": "s1", "starts_at": "2026-01-01T10:00:00Z", "ends_at": "2026-01-01T11:00:00Z"}],
            "reservations": [
                {"id": "r1", "status": "confirmed", "target_resource": "res1", "schedule": "s1", "party_size": party},
                {"id": "r2", "status": "confirmed", "target_resource": "res1", "schedule": "s1", "party_size": 1}
            ]
        })
    };
    // Negative party_size masked overbooking; float quantity skipped
    // the check entirely; string party_size silently became 1.
    for ds in [
        base(json!(-5), json!(1)),
        base(json!(5), json!(1.5)),
        base(json!("5"), json!(1)),
    ] {
        let v = validate(&ds);
        assert!(!v.is_empty(), "malformed booking validated clean: {ds}");
        assert!(
            v.iter()
                .any(|s| s.contains("MALFORMED") || s.contains("OVERBOOKED")),
            "{v:?}"
        );
    }
    // Invalid calendar dates / offsets / inverted windows were parsed
    // into instants or silently ignored.
    for (start, end) in [
        ("2026-02-31T10:00:00Z", "2026-02-31T11:00:00Z"),
        ("2026-01-01T10:00:00+99:99", "2026-01-01T11:00:00+99:99"),
        ("2026-01-01T11:00:00Z", "2026-01-01T10:00:00Z"),
        ("2026/01/01 10:00:00Z", "2026/01/01 11:00:00Z"),
    ] {
        let mut ds = base(json!(5), json!(1));
        ds["schedules"][0]["starts_at"] = json!(start);
        ds["schedules"][0]["ends_at"] = json!(end);
        let v = validate(&ds);
        assert!(
            v.iter().any(|s| s.contains("MALFORMED")),
            "{start} -> {v:?}"
        );
    }
    // Duplicate schedule/resource ids silently overwrote.
    let mut ds = base(json!(1), json!(10));
    ds["schedules"].as_array_mut().unwrap().push(json!({
        "id": "s1", "starts_at": "2026-01-02T10:00:00Z", "ends_at": "2026-01-02T11:00:00Z"
    }));
    assert!(
        validate(&ds).iter().any(|s| s.contains("duplicate")),
        "{:?}",
        validate(&ds)
    );
}

#[test]
fn cycle_through_duplicate_ids_detected() {
    // Duplicate work-order records: only the first record's edges were
    // searched, so a cycle through the second record was missed.
    let ds = json!({"work_orders": [
        {"id": "a", "depends_on": []},
        {"id": "a", "depends_on": ["b"]},
        {"id": "b", "depends_on": ["a"]}
    ]});
    assert!(
        validate(&ds)
            .iter()
            .any(|s| s.contains("WORKORDER_DEPENDS_ON_CYCLE")),
        "{:?}",
        validate(&ds)
    );
}

#[test]
fn canonical_json_jcs_short_escapes() {
    // RFC 8785 requires the short escapes for backspace/formfeed;
    // \u0008 / \u000c digests diverge from every other JCS signer.
    assert_eq!(
        canonical_json(&json!({"s": "\u{0008}\u{000c}\n\r\t\"\\"})),
        "{\"s\":\"\\b\\f\\n\\r\\t\\\"\\\\\"}"
    );
    // Other controls keep the \u00xx form; DEL stays raw.
    assert_eq!(
        canonical_json(&json!("\u{0001}\u{007f}")),
        "\"\\u0001\u{007f}\""
    );
}
