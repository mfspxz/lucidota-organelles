use wreck_canon::{demo_canon, CanonRule, CanonStore};
fn rule(id: &str, supersedes: Option<&str>) -> CanonRule {
    CanonRule {
        id: id.into(),
        statement: format!("stmt {id}"),
        authority: "test".into(),
        created: "2026-12-29".into(),
        supersedes: supersedes.map(|s| s.to_string()),
        forbids_contract: None,
        contract_file_patterns: vec![],
    }
}
#[test]
fn active_sorted_and_policy_exact() {
    let mut s = CanonStore::new();
    let mut b = rule("B", None);
    b.forbids_contract = Some("c.b".into());
    b.contract_file_patterns = vec!["src/b*".into()];
    s.insert(b);
    s.insert(rule("A", None));
    let ids: Vec<_> = s.active().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["A", "B"]);
    let p = s.to_policy();
    assert_eq!(p.rules.len(), 1);
    assert_eq!(p.rules[0].forbidden_contract, "c.b");
    assert_eq!(p.rules[0].file_patterns, vec!["src/b*".to_string()]);
    assert!(p.rules[0].reason.contains("stmt B"));
}
#[test]
fn duplicate_id_first_wins_append_only() {
    let mut s = CanonStore::new();
    s.insert(rule("R", None));
    let mut dup = rule("R", None);
    dup.statement = "rewritten".into();
    s.insert(dup);
    assert_eq!(s.get("R").unwrap().statement, "stmt R");
    assert_eq!(s.active().len(), 1);
}
#[test]
fn self_supersede_and_cycle_rejected() {
    let mut s = CanonStore::new();
    s.insert(rule("S", Some("S")));
    assert!(
        s.get("S").is_none(),
        "self-superseding rule must not enter store"
    );
    s.insert(rule("A", Some("B"))); // forward reference allowed
    s.insert(rule("B", Some("A"))); // would close cycle A<->B
    assert!(s.get("B").is_none());
    assert_eq!(
        s.active().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["A"]
    );
}
#[test]
fn invalid_rules_rejected() {
    let mut s = CanonStore::new();
    s.insert(rule("", None));
    let mut r = rule("X", None);
    r.statement = "  ".into();
    s.insert(r);
    let mut r = rule("Y", None);
    r.authority = "".into();
    s.insert(r);
    let mut r = rule("Z", None);
    r.contract_file_patterns = vec!["".into()];
    s.insert(r);
    assert_eq!(s.active().len(), 0);
}
#[test]
fn from_json_duplicates_and_invalid_error() {
    let dup = serde_json::to_string(&vec![rule("R", None), rule("R", None)]).unwrap();
    assert!(CanonStore::from_json(&dup).is_err());
    let bad = serde_json::to_string(&vec![rule("", None)]).unwrap();
    assert!(CanonStore::from_json(&bad).is_err());
    assert!(CanonStore::from_json("not json").is_err());
    assert!(CanonStore::from_json("{}").is_err());
    let ok =
        CanonStore::from_json(&serde_json::to_string(&vec![rule("R", None)]).unwrap()).unwrap();
    assert_eq!(ok.active().len(), 1);
}
#[test]
fn demo_and_supersede_chain() {
    let mut s = demo_canon();
    s.insert(rule("CANON-31c", Some("CANON-31b")));
    s.insert(rule("CANON-31b", Some("CANON-31")));
    let ids: Vec<_> = s.active().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["CANON-17", "CANON-31c"]);
    assert!(s.get("CANON-31").is_some(), "history preserved");
}
