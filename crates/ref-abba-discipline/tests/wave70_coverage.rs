//! Wave70: closed schemas, identity bounds, ignored row fields, validation order.
//! Composition: 1 valid + 4 defect + 1 guard/property.
use ref_abba_discipline::{handle_op, manifest};
use serde_json::json;
fn row(extra: serde_json::Value) -> serde_json::Value {
    let mut r = json!({"path":"docs/a.md","has_claim_discipline_section":true,"declares_abba3_5_local":true,"missing_lenses":[]});
    for (k, v) in extra.as_object().unwrap() {
        r[k] = v.clone();
    }
    json!({"rows":[r], "expected_count":1})
}
#[test]
fn valid_semantics_preserved() {
    let a = handle_op(
        "audit",
        &json!({"text":"Claim-state: x","id":"rfc-1","path":"docs/a.md"}),
    )
    .unwrap();
    assert_eq!(a["present_lenses"], json!(["claim_state"]));
    assert_eq!(a["subject_id"], json!("rfc-1"));
    let r = handle_op("report", &row(json!({"subject_id":"rfc-1","title":"T","exists":true,"present_lenses":["claim_state"]}))).unwrap();
    assert_eq!(r["passed"], json!(true));
    assert_eq!(r["errors"], json!([]));
}
#[test]
fn schema_closed_optionals_declared() {
    for c in manifest().contracts {
        assert_eq!(c.input_schema["additionalProperties"], false, "{}", c.op);
        assert!(c.input_schema["properties"].is_object(), "{}", c.op);
    }
    let m = manifest();
    for f in ["id", "title", "path", "exists"] {
        assert!(
            m.contracts[0].input_schema["properties"].get(f).is_some(),
            "{f}"
        );
    }
    assert!(m.contracts[1].input_schema["properties"]
        .get("expected_count")
        .is_some());
    assert_eq!(
        m.contracts[1].input_schema["properties"]["rows"]["maxItems"],
        100000
    );
}
#[test]
fn identity_fields_bounded_unpadded() {
    for bad in [
        json!({"text":"x","id":" rfc-1"}),
        json!({"text":"x","path":" docs/a.md"}),
        json!({"text":"x","id":"x".repeat(4097)}),
        json!({"text":"x","path":"x".repeat(4097)}),
        json!({"text":"x","title":"x".repeat(4097)}),
    ] {
        assert!(handle_op("audit", &bad).is_err(), "{bad}");
    }
    let mut bad = row(json!({}));
    bad["rows"][0]["path"] = json!("x".repeat(4097));
    assert!(handle_op("report", &bad).is_err());
}
#[test]
fn report_optional_row_fields_validated() {
    // Allowed-but-ignored fields must not pass mistyped or inconsistent.
    for extra in [
        json!({"subject_id":7}),
        json!({"title":[]}),
        json!({"exists":"yes"}),
        json!({"present_lenses":"claim_state"}),
        json!({"present_lenses":["bogus"]}),
        json!({"present_lenses":["claim_state","claim_state"]}),
        json!({"present_lenses":["claim_state"],"missing_lenses":["claim_state"]}),
    ] {
        assert!(handle_op("report", &row(extra.clone())).is_err(), "{extra}");
    }
}
#[test]
fn mistyped_optionals_not_masked() {
    let e = handle_op("audit", &json!({"exists":"yes"})).unwrap_err();
    assert!(e.message.contains("exists"), "{}", e.message);
    let e = handle_op("report", &json!({"rows":[{}],"expected_count":"x"})).unwrap_err();
    assert!(e.message.contains("expected_count"), "{}", e.message);
}
#[test]
fn guard_empty_audit_and_default_expected() {
    let a = handle_op("audit", &json!({"text":""})).unwrap();
    assert_eq!(a["exists"], json!(true));
    assert_eq!(a["subject_id"], json!(null));
    assert_eq!(a["present_lenses"], json!([]));
    let r = handle_op("report", &json!({"rows":[]})).unwrap();
    assert_eq!(r["passed"], json!(false)); // default expected_count 20
    assert_eq!(r["subject_rfc_count"], json!(0));
}
