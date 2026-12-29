use ref_abba_discipline::handle_op;
use serde_json::json;

const ALL_LENSES: [&str; 5] = [
    "claim_state",
    "naming_integrity",
    "operational_proportionality",
    "provenance_count_and_reason",
    "reuse_before_reinvention",
];

fn full_text() -> String {
    [
        "## 0. Claim Discipline",
        "ABBA3^5 is a local operator instruction, not an established external term.",
        "Claim-state: proven.",
        "Provenance-count-and-reason: one source.",
        "Naming-integrity: checked.",
        "Reuse-before-reinvention: checked.",
        "Operational-proportionality: checked.",
    ]
    .join("\n")
}

#[test]
fn audit_exact_full() {
    let out = handle_op(
        "audit",
        &json!({"text": full_text(), "id": "rfc-1", "title": "T",
                "path": "docs/rfc-1.md", "exists": false}),
    )
    .unwrap();
    assert_eq!(out["subject_id"], json!("rfc-1"));
    assert_eq!(out["title"], json!("T"));
    assert_eq!(out["path"], json!("docs/rfc-1.md"));
    assert_eq!(out["exists"], json!(false));
    assert_eq!(out["has_claim_discipline_section"], json!(true));
    assert_eq!(out["declares_abba3_5_local"], json!(true));
    assert_eq!(out["present_lenses"], json!(ALL_LENSES));
    assert_eq!(out["missing_lenses"], json!([]));
}

#[test]
fn audit_exact_empty() {
    let out = handle_op("audit", &json!({"text": ""})).unwrap();
    assert_eq!(out["subject_id"], json!(null));
    assert_eq!(out["exists"], json!(true));
    assert_eq!(out["has_claim_discipline_section"], json!(false));
    assert_eq!(out["declares_abba3_5_local"], json!(false));
    assert_eq!(out["present_lenses"], json!([]));
    assert_eq!(out["missing_lenses"], json!(ALL_LENSES));
    let partial = handle_op("audit", &json!({"text": "claim-STATE: x"})).unwrap();
    assert_eq!(partial["present_lenses"], json!(["claim_state"]));
}

#[test]
fn report_exact() {
    let good = |path: &str| {
        json!({"path": path, "has_claim_discipline_section": true,
               "declares_abba3_5_local": true, "missing_lenses": []})
    };
    let out = handle_op(
        "report",
        &json!({"rows": [good("a.md"), good("b.md")], "expected_count": 2}),
    )
    .unwrap();
    assert_eq!(out["schema"], json!("lucidota.rfc_claim_discipline.v1"));
    assert_eq!(out["passed"], json!(true));
    assert_eq!(out["operator_audit_label"], json!("ABBA3^5"));
    assert_eq!(
        out["operator_audit_label_status"],
        json!("local_operator_instruction_not_external_domain_term")
    );
    assert_eq!(out["required_lenses"], json!(ALL_LENSES));
    assert_eq!(out["subject_rfc_count"], json!(2));
    assert_eq!(out["errors"], json!([]));
    let bad = handle_op(
        "report",
        &json!({"rows": [{"path": "r1", "has_claim_discipline_section": false,
                          "declares_abba3_5_local": false,
                          "missing_lenses": ["claim_state", "naming_integrity"]}],
                "expected_count": 1}),
    )
    .unwrap();
    assert_eq!(bad["passed"], json!(false));
    assert_eq!(
        bad["errors"],
        json!([
            "missing_claim_discipline:r1",
            "missing_abba3_5_local_label:r1",
            "missing_required_lenses:r1:claim_state,naming_integrity"
        ])
    );
}

#[test]
fn audit_malformed_metadata_rejected() {
    // exists "false" used to default to true; id/title/path passed through any type.
    assert!(handle_op("audit", &json!({"text": "x", "exists": "false"})).is_err());
    assert!(handle_op("audit", &json!({"text": "x", "id": 1})).is_err());
    assert!(handle_op("audit", &json!({"text": "x", "title": []})).is_err());
    assert!(handle_op("audit", &json!({"text": "x", "path": {}})).is_err());
    assert!(handle_op("audit", &json!({})).is_err());
}

#[test]
fn report_malformed_rows_rejected() {
    assert!(handle_op("report", &json!({})).is_err());
    assert!(handle_op("report", &json!({"rows": "x"})).is_err());
    assert!(handle_op("report", &json!({"rows": [{}]})).is_err());
    let row = |patch: serde_json::Value| {
        let mut r = json!({"path": "a.md", "has_claim_discipline_section": true,
                           "declares_abba3_5_local": true, "missing_lenses": []});
        r.as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        json!({"rows": [r], "expected_count": 1})
    };
    assert!(handle_op("report", &row(json!({"path": ""}))).is_err());
    assert!(handle_op(
        "report",
        &row(json!({"has_claim_discipline_section": "yes"}))
    )
    .is_err());
    assert!(handle_op("report", &row(json!({"declares_abba3_5_local": 1}))).is_err());
    assert!(handle_op("report", &row(json!({"missing_lenses": "claim_state"}))).is_err());
    assert!(handle_op("report", &row(json!({"missing_lenses": ["bogus"]}))).is_err());
    assert!(handle_op(
        "report",
        &row(json!({"missing_lenses": ["claim_state", "claim_state"]}))
    )
    .is_err());
    let dup = json!({"path": "a.md", "has_claim_discipline_section": true,
                     "declares_abba3_5_local": true, "missing_lenses": []});
    assert!(handle_op(
        "report",
        &json!({"rows": [dup.clone(), dup], "expected_count": 2})
    )
    .is_err());
}

#[test]
fn report_malformed_expected_rejected() {
    for expected in [json!("2"), json!(-1), json!(1.5)] {
        assert!(
            handle_op("report", &json!({"rows": [], "expected_count": expected})).is_err(),
            "expected {expected}"
        );
    }
    let zero = handle_op("report", &json!({"rows": [], "expected_count": 0})).unwrap();
    assert_eq!(zero["passed"], json!(true));
    let mismatch = handle_op("report", &json!({"rows": [], "expected_count": 3})).unwrap();
    assert_eq!(mismatch["passed"], json!(false));
    assert_eq!(mismatch["errors"], json!([]));
    // Absent expected_count keeps the documented default of 20.
    let defaulted = handle_op("report", &json!({"rows": []})).unwrap();
    assert_eq!(defaulted["passed"], json!(false));
    assert_eq!(defaulted["subject_rfc_count"], json!(0));
}
