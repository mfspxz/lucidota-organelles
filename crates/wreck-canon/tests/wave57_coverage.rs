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
fn valid_forward_ref_and_policy_preserved() {
    let mut s = CanonStore::new();
    let mut b = rule("B");
    b.supersedes = Some("A".into());
    b.forbids_contract = Some("c.x".into());
    b.contract_file_patterns = vec!["src/x*".into()];
    s.try_insert(b).unwrap();
    s.try_insert(rule("A")).unwrap();
    assert_eq!(
        s.active().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["B"]
    );
    assert_eq!(s.to_policy().rules[0].forbidden_contract, "c.x");
    assert!(CanonStore::from_json("[]").unwrap().active().is_empty());
}
#[test]
fn padded_or_control_id_rejected() {
    for id in [" R", "R ", "R\u{0}x", "R\n", "\t", " R "] {
        let mut s = CanonStore::new();
        assert!(s.try_insert(rule(id)).is_err(), "{id:?}");
        assert!(s.active().is_empty());
    }
    // padded twin must not bypass duplicate-id append-only rule
    let mut s = CanonStore::new();
    s.try_insert(rule("R")).unwrap();
    assert!(s.try_insert(rule(" R")).is_err());
    assert_eq!(s.active().len(), 1);
}
#[test]
fn padded_supersedes_and_forbids_rejected() {
    for sup in [" A", "A ", "", "\u{0}"] {
        let mut s = CanonStore::new();
        s.try_insert(rule("A")).unwrap();
        let mut b = rule("B");
        b.supersedes = Some(sup.into());
        assert!(s.try_insert(b).is_err(), "supersedes {sup:?}");
    }
    for f in ["", " c.x", "c.x ", "c\nx"] {
        let mut s = CanonStore::new();
        let mut b = rule("B");
        b.forbids_contract = Some(f.into());
        assert!(s.try_insert(b).is_err(), "forbids {f:?}");
        assert!(s.to_policy().rules.is_empty());
    }
}
#[test]
fn duplicate_or_padded_patterns_rejected() {
    for pats in [
        vec!["src/x*", "src/x*"],
        vec![" src/x*"],
        vec!["src/x* "],
        vec!["src/\nx*"],
        vec![" "],
    ] {
        let mut s = CanonStore::new();
        let mut b = rule("B");
        b.contract_file_patterns = pats.iter().map(|p| p.to_string()).collect();
        assert!(s.try_insert(b).is_err(), "{pats:?}");
    }
}
#[test]
fn unknown_json_fields_rejected() {
    let j = r#"[{"id":"R","statement":"s","authority":"a","created":"2026-12-29","supersedes":null,"forbids_contract":null,"contract_file_patterns":[],"admin":true}]"#;
    assert!(CanonStore::from_json(j).is_err());
    let j2 =
        r#"[{"id":"R","statement":"s","authority":"a","created":"2026-12-29","supersede":null}]"#;
    assert!(
        CanonStore::from_json(j2).is_err(),
        "typo'd supersedes must not be silently dropped"
    );
}
#[test]
fn blank_or_padded_created_rejected() {
    for c in [" ", " 2026-12-29", "2026-12-29 ", "2026\n12"] {
        let mut s = CanonStore::new();
        let mut b = rule("B");
        b.created = c.into();
        assert!(s.try_insert(b).is_err(), "{c:?}");
    }
}
