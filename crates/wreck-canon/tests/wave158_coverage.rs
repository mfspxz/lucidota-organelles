//! Wave158 coverage (HOLD Jan1). Library crate: no manifest/CLI —
//! defect-named tests instead, none invented.
use wreck_canon::{CanonRule, CanonStore};
fn rule(id: &str) -> CanonRule {
    CanonRule {
        id: id.into(),
        statement: "stmt".into(),
        authority: "auth".into(),
        created: "2026-12-29".into(),
        supersedes: None,
        forbids_contract: None,
        contract_file_patterns: vec![],
    }
}
#[test]
fn valid_semantics_preserved_wave158() {
    let mut s = CanonStore::new();
    s.try_insert(rule("A")).unwrap();
    let mut b = rule("B");
    b.created = "2026-12-30".into();
    b.supersedes = Some("A".into());
    s.try_insert(b).unwrap();
    assert_eq!(s.active().len(), 1);
    assert!(s.get("A").is_some());
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    for bad in ["R\u{e0100}", "R\u{3164}", "R\u{2800}", "\u{115f}R"] {
        let mut s = CanonStore::new();
        assert!(s.try_insert(rule(bad)).is_err(), "id {bad:?} admitted");
    }
    let mut r = rule("R");
    r.statement = "no\u{e0100}merges".into();
    assert!(CanonStore::new().try_insert(r).is_err());
    // from_json error echo masks extended invisibles, marks truncation.
    let big = format!("x\u{e0100}{}", "y".repeat(300));
    let j = format!(
        r#"[{{"id":"R","statement":"s","authority":"a","created":"2026-12-29","{big}":1}}]"#
    );
    let e = CanonStore::from_json(&j).unwrap_err();
    assert!(!e.contains('\u{e0100}'), "leaked {e:?}");
    assert!(e.contains('\u{2026}'), "no marker {e}");
}
#[test]
fn missing_null_mistyped_distinct() {
    // Missing required field names it; null/mistyped name the field.
    let e = CanonStore::from_json(r#"[{"statement":"s","authority":"a","created":"2026-12-29"}]"#)
        .unwrap_err();
    assert!(e.contains("id"), "{e}");
    let e = CanonStore::from_json(
        r#"[{"id":null,"statement":"s","authority":"a","created":"2026-12-29"}]"#,
    )
    .unwrap_err();
    assert!(e.contains("id"), "{e}");
    let e = CanonStore::from_json(
        r#"[{"id":1,"statement":"s","authority":"a","created":"2026-12-29"}]"#,
    )
    .unwrap_err();
    assert!(e.contains("id"), "{e}");
    // Unknown-field echo masks extended invisibles.
    let e = CanonStore::from_json(
        "[{\"id\":\"R\",\"statement\":\"s\",\"authority\":\"a\",\"created\":\"2026-12-29\",\"bogus\u{e0100}\":1}]",
    )
    .unwrap_err();
    assert!(!e.contains('\u{e0100}'), "{e:?}");
}
#[test]
fn non_object_and_core_pattern_prefix() {
    // Non-array top level refused naming the shape.
    assert!(CanonStore::from_json("{}").is_err());
    assert!(CanonStore::from_json("null").is_err());
    // Omitted optionals default to None (explicit serde default;
    // pristine already did this via Option — guard, not defect).
    let s = CanonStore::from_json(
        r#"[{"id":"R","statement":"s","authority":"a","created":"2026-12-29"}]"#,
    )
    .unwrap();
    assert_eq!(s.active().len(), 1);
    assert!(s.active()[0].supersedes.is_none() && s.active()[0].forbids_contract.is_none());
    let s = CanonStore::from_json(r#"[{"id":"R","statement":"s","authority":"a","created":"2026-12-29","supersedes":null,"forbids_contract":null}]"#).unwrap();
    assert_eq!(s.active().len(), 1);
    // Core: "src/*" is a bounded prefix the matcher honors
    // (prefix "src/") but pattern_shape rejected it; "*" alone
    // and exact trailing-slash stay refused.
    let mut r = rule("P");
    r.forbids_contract = Some("c.x".into());
    r.contract_file_patterns = vec!["src/*".into()];
    let mut s = CanonStore::new();
    s.try_insert(r).unwrap();
    assert_eq!(
        s.to_policy().rules[0].file_patterns,
        vec!["src/*".to_string()]
    );
    for bad in ["*", "src/", "src//*", "src/**"] {
        let mut r = rule("Q");
        r.forbids_contract = Some("c.x".into());
        r.contract_file_patterns = vec![bad.into()];
        assert!(
            CanonStore::new().try_insert(r).is_err(),
            "pattern {bad:?} admitted"
        );
    }
}
#[test]
fn defect_duplicate_keys_escaped_rejected() {
    let dup = r#"[{"id":"R","id":"S","statement":"s","authority":"a","created":"2026-12-29"}]"#;
    assert!(CanonStore::from_json(dup).is_err());
    let dup2 = "[{\"id\":\"R\",\"\\u0069d\":\"S\",\"statement\":\"s\",\"authority\":\"a\",\"created\":\"2026-12-29\"}]";
    assert!(CanonStore::from_json(dup2).is_err());
    // Duplicate detection also fires after an array value.
    let dup3 = r#"[{"id":"R","contract_file_patterns":[],"id":"S","statement":"s","authority":"a","created":"2026-12-29"}]"#;
    assert!(CanonStore::from_json(dup3).is_err());
    // Extended-invisible supersedes identity refused.
    let mut r = rule("S");
    r.supersedes = Some("R\u{e0100}".into());
    assert!(CanonStore::new().try_insert(r).is_err());
}
#[test]
fn defect_statement_newline_tab_stay_data() {
    let mut r = rule("R");
    r.statement = "line one\n\tline two".into();
    assert!(CanonStore::new().try_insert(r).is_ok());
    let mut r = rule("R2");
    r.authority = "auth\u{e0100}".into();
    assert!(CanonStore::new().try_insert(r).is_err());
}
