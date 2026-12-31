// Wave89: wreck-canon (15 tests at wave start).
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
fn valid_semantics_preserved() {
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
    assert_eq!(s.to_policy().rules.len(), 1);
}
#[test]
fn invisible_padding_identities_rejected() {
    for id in ["\u{feff}R", "R\u{200b}", "\u{2060}R", "R\u{00ad}"] {
        let mut s = CanonStore::new();
        assert!(s.try_insert(rule(id)).is_err(), "{id:?}");
    }
    // invisible twin must not bypass duplicate-id append-only rule
    let mut s = CanonStore::new();
    s.try_insert(rule("R")).unwrap();
    assert!(s.try_insert(rule("\u{feff}R")).is_err());
    assert_eq!(s.active().len(), 1);
    let mut b = rule("B");
    b.supersedes = Some("\u{feff}A".into());
    assert!(CanonStore::new().try_insert(b).is_err());
    let mut b = rule("B");
    b.forbids_contract = Some("c.x\u{200b}".into());
    assert!(CanonStore::new().try_insert(b).is_err());
}
#[test]
fn control_chars_in_statement_and_authority_rejected() {
    for (field, val) in [
        ("statement", "no\u{0}merges"),
        ("statement", "esc\u{1b}[31mred"),
        ("authority", "contract\u{7}C-1"),
        ("authority", "a\u{85}b"),
    ] {
        let mut r = rule("R");
        if field == "statement" {
            r.statement = val.into();
        } else {
            r.authority = val.into();
        }
        assert!(CanonStore::new().try_insert(r).is_err(), "{field} {val:?}");
    }
    // ordinary multiline statement stays valid
    let mut r = rule("R");
    r.statement = "line one\nline two".into();
    assert!(CanonStore::new().try_insert(r).is_ok());
}
#[test]
fn created_must_be_real_calendar_date() {
    for c in [
        "banana",
        "2026-13-01",
        "2026-02-30",
        "2023-02-29",
        "0000-01-01",
        "2026-1-1",
        "20261229",
    ] {
        let mut r = rule("R");
        r.created = c.into();
        assert!(CanonStore::new().try_insert(r).is_err(), "created {c}");
    }
    let mut r = rule("R");
    r.created = "2024-02-29".into();
    assert!(CanonStore::new().try_insert(r).is_ok());
}
#[test]
fn patterns_without_forbids_contract_rejected_not_dropped() {
    let mut r = rule("R");
    r.contract_file_patterns = vec!["src/auth*".into()];
    let mut s = CanonStore::new();
    assert!(
        s.try_insert(r).is_err(),
        "patterns silently dropped by to_policy"
    );
    assert!(s.active().is_empty());
}
#[test]
fn branching_supersession_rejected() {
    let mut s = CanonStore::new();
    s.try_insert(rule("A")).unwrap();
    let mut b = rule("B");
    b.supersedes = Some("A".into());
    s.try_insert(b).unwrap();
    let mut c = rule("C");
    c.supersedes = Some("A".into());
    assert!(
        s.try_insert(c).is_err(),
        "two active successors of A is ambiguous"
    );
    assert_eq!(
        s.active().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["B"]
    );
    // linear chain still works
    let mut d = rule("D");
    d.supersedes = Some("B".into());
    s.try_insert(d).unwrap();
    assert_eq!(
        s.active().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["D"]
    );
}
