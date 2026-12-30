//! Wave62 coverage: unknown fields/op, unicode whitespace, invisible
//! format chars, raw id bound (HOLD Jan1).
use ref_capability_gap::{handle_op, manifest, normalize_id};
use serde_json::json;

#[test]
fn valid_semantics_preserved() {
    let o = handle_op(
        "gap",
        &json!({"required": ["A_B", "c\td"], "available": ["a-b"]}),
    )
    .unwrap();
    assert_eq!(o["missing"], json!(["c-d"]));
    assert_eq!(o["coverage"], 0.5);
    let o = handle_op("frequency", &json!({"items": ["a", "A", "b"]})).unwrap();
    assert_eq!(o["counts"][0], json!({"id": "a", "count": 2}));
    assert_eq!(normalize_id(" Capability_Gap ").unwrap(), "capability-gap");
}

#[test]
fn unknown_fields_and_closed_schema() {
    // Cross-op / typo'd fields were silently ignored; schemas open.
    assert!(handle_op(
        "gap",
        &json!({"required": ["a"], "available": [], "items": ["a"]})
    )
    .is_err());
    assert!(handle_op("frequency", &json!({"items": ["a"], "required": ["a"]})).is_err());
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
    }
}

#[test]
fn unknown_op_not_found_before_shape() {
    // Unknown op was masked by the object-shape check ("rejected").
    let e = handle_op("gapp", &json!([])).unwrap_err();
    assert_eq!(e.code, "not_found");
    let e = handle_op("gap", &json!([])).unwrap_err();
    assert_eq!(e.code, "rejected");
}

#[test]
fn unicode_whitespace_separators() {
    // trim() removes NBSP/em-space at the edges but internal ones were
    // retained, so "a\u{a0}b" and "a b" normalized to different ids.
    assert_eq!(normalize_id("a\u{a0}b").unwrap(), "a-b");
    assert_eq!(normalize_id("a\u{2003}b").unwrap(), "a-b");
    let o = handle_op(
        "gap",
        &json!({"required": ["a\u{a0}b"], "available": ["a-b"]}),
    )
    .unwrap();
    assert_eq!(o["complete"], true);
}

#[test]
fn invisible_format_chars_rejected() {
    // Zero-width / bidi / BOM / soft-hyphen made ids invisibly distinct
    // from their visible form ("a\u{200b}b" vs "ab").
    for raw in [
        "a\u{200b}b",
        "a\u{feff}b",
        "a\u{00ad}b",
        "a\u{202e}b",
        "a\u{2060}b",
    ] {
        assert!(normalize_id(raw).is_err(), "{raw:?}");
    }
    assert!(handle_op(
        "gap",
        &json!({"required": ["a\u{200b}b"], "available": ["ab"]})
    )
    .is_err());
}

#[test]
fn raw_id_length_bounded() {
    // One id's raw length was unbounded: megabytes of separators were
    // scanned to produce a short (or empty) normalized id.
    assert!(normalize_id(&"-".repeat(100_000)).is_err());
    assert!(normalize_id(&format!("a{}b", "-".repeat(100_000))).is_err());
    assert_eq!(
        normalize_id(&format!("a{}b", "-".repeat(100))).unwrap(),
        "a-b"
    );
}
