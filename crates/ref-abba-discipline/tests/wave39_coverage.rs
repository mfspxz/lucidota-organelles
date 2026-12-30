use ref_abba_discipline::handle_op;
use serde_json::json;

const FULL: &str = "## 0. Claim Discipline\nABBA3^5 local operator instruction not an established external term\nClaim-state: a\nProvenance-count-and-reason: b\nNaming-integrity: c\nReuse-before-reinvention: d\nOperational-proportionality: e\n";

#[test]
fn audit_and_report_exact() {
    let out = handle_op(
        "audit",
        &json!({"text": FULL, "id": "RFC-1", "path": "a.md"}),
    )
    .unwrap();
    assert_eq!(out["missing_lenses"], json!([]));
    assert_eq!(out["has_claim_discipline_section"], json!(true));
    assert_eq!(out["declares_abba3_5_local"], json!(true));
    assert_eq!(out["exists"], json!(true));
    let row = json!({"path": "a.md", "has_claim_discipline_section": true,
        "declares_abba3_5_local": true, "missing_lenses": [],
        "subject_id": "RFC-1", "title": null, "exists": true,
        "present_lenses": ["claim_state"]});
    let rep = handle_op("report", &json!({"rows": [row], "expected_count": 1})).unwrap();
    assert_eq!(rep["passed"], json!(true));
    assert_eq!(rep["subject_rfc_count"], json!(1));
}

#[test]
fn unknown_fields_rejected() {
    assert!(handle_op("audit", &json!({"text": FULL, "exist": false})).is_err());
    assert!(handle_op("report", &json!({"rows": [], "expected_coun": 0})).is_err());
    assert!(handle_op("audit", &json!([])).is_err());
    let row = json!({"path": "a.md", "has_claim_discipline_section": true,
        "declares_abba3_5_local": true, "missing_lenses": [], "bogus": 1});
    assert!(handle_op("report", &json!({"rows": [row], "expected_count": 1})).is_err());
}

#[test]
fn unknown_op_not_found() {
    assert_eq!(
        handle_op("auditt", &json!({})).unwrap_err().code,
        "not_found"
    );
}

#[test]
fn inputs_capped() {
    let big = "x".repeat(1_000_001);
    assert!(handle_op("audit", &json!({"text": big})).is_err());
    let rows: Vec<_> = (0..100_001)
        .map(|i| {
            json!({"path": format!("r{i}.md"), "has_claim_discipline_section": true,
            "declares_abba3_5_local": true, "missing_lenses": []})
        })
        .collect();
    assert!(handle_op("report", &json!({"rows": rows})).is_err());
}

#[test]
fn blank_metadata_and_padded_paths() {
    assert!(handle_op("audit", &json!({"text": FULL, "id": "  "})).is_err());
    assert!(handle_op("audit", &json!({"text": FULL, "path": " "})).is_err());
    let mk = |p: &str| {
        json!({"path": p, "has_claim_discipline_section": true,
        "declares_abba3_5_local": true, "missing_lenses": []})
    };
    // Padded duplicate of an existing path is a duplicate, not a second RFC.
    assert!(handle_op(
        "report",
        &json!({"rows": [mk("a.md"), mk(" a.md ")],
        "expected_count": 2})
    )
    .is_err());
}

#[test]
fn audit_empty_text_exact() {
    let out = handle_op("audit", &json!({"text": ""})).unwrap();
    assert_eq!(out["present_lenses"], json!([]));
    assert_eq!(out["missing_lenses"].as_array().unwrap().len(), 5);
    assert_eq!(out["subject_id"], json!(null));
}
