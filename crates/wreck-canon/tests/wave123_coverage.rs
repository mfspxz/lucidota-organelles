// Wave123: wreck-canon (21 tests at wave start).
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
    s.try_insert(rule("A")).unwrap();
    let mut b = rule("B");
    b.created = "2026-12-30".into();
    b.supersedes = Some("A".into());
    b.forbids_contract = Some("c.x".into());
    b.contract_file_patterns = vec!["src/x*".into(), "docs/readme.md".into()];
    s.try_insert(b).unwrap();
    assert_eq!(
        s.active().iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["B"]
    );
    assert_eq!(s.to_policy().rules[0].file_patterns.len(), 2);
}
#[test]
fn bidi_invisible_identities_and_text_rejected() {
    for id in [
        "R\u{202e}",
        "\u{2066}R",
        "R\u{061c}",
        "R\u{200e}",
        "R\u{180e}",
    ] {
        let mut s = CanonStore::new();
        assert!(s.try_insert(rule(id)).is_err(), "{id:?} admitted");
    }
    let mut r = rule("R");
    r.statement = "safe\u{202e}evil".into();
    assert!(CanonStore::new().try_insert(r).is_err());
    let mut r = rule("R");
    r.authority = "\u{2066}operator".into();
    assert!(CanonStore::new().try_insert(r).is_err());
    let mut r = rule("R");
    r.statement = "\u{200b}\u{2060}".into();
    assert!(
        CanonStore::new().try_insert(r).is_err(),
        "invisible-only statement"
    );
    let mut r = rule("R");
    r.forbids_contract = Some("c\u{202e}x".into());
    r.contract_file_patterns = vec!["src/x*".into()];
    assert!(CanonStore::new().try_insert(r).is_err());
}
#[test]
fn pattern_shape_must_match_matcher_semantics() {
    for p in [
        "*",
        "src/*x",
        "src/**",
        "src/auth**",
        "src\\auth*",
        "./src/auth*",
        "src//auth*",
        "../src*",
        "/src*",
        "src/./auth*",
    ] {
        let mut r = rule("R");
        r.forbids_contract = Some("c.x".into());
        r.contract_file_patterns = vec![p.into()];
        assert!(
            CanonStore::new().try_insert(r).is_err(),
            "pattern {p:?} admitted"
        );
    }
}
#[test]
fn supersession_cannot_predate_predecessor() {
    let mut s = CanonStore::new();
    s.try_insert(rule("A")).unwrap();
    let mut b = rule("B");
    b.created = "2026-12-28".into();
    b.supersedes = Some("A".into());
    assert!(s.try_insert(b).is_err(), "backdated successor admitted");
    // Forward reference: successor first, then a predecessor dated after it.
    let mut s = CanonStore::new();
    let mut b = rule("B");
    b.supersedes = Some("A".into());
    s.try_insert(b).unwrap();
    let mut a = rule("A");
    a.created = "2026-12-30".into();
    assert!(s.try_insert(a).is_err(), "predecessor postdates successor");
}
#[test]
fn from_json_echoes_bounded_and_duplicate_keys_rejected() {
    let big = "x".repeat(5000);
    let j = format!(
        r#"[{{"id":"R","statement":"s","authority":"a","created":"2026-12-29","supersedes":null,"forbids_contract":null,"contract_file_patterns":[],"{big}\u001b":1}}]"#
    );
    let e = CanonStore::from_json(&j).unwrap_err();
    assert!(e.len() <= 256, "echo {} chars", e.len());
    assert!(!e.contains('\u{1b}'), "{e:?}");
    let dup = r#"[{"id":"R","id":"S","statement":"s","authority":"a","created":"2026-12-29","supersedes":null,"forbids_contract":null,"contract_file_patterns":[]}]"#;
    assert!(
        CanonStore::from_json(dup).is_err(),
        "duplicate key last-wins"
    );
}
#[test]
fn char_caps_are_chars_and_store_is_capped() {
    let mut r = rule(&"é".repeat(200));
    r.statement = "é".repeat(60_000);
    r.authority = "é".repeat(60_000);
    assert!(
        CanonStore::new().try_insert(r).is_ok(),
        "multibyte within char caps refused"
    );
    let mut s = CanonStore::new();
    for i in 0..100_000 {
        s.try_insert(rule(&format!("R{i}"))).unwrap();
    }
    assert!(
        s.try_insert(rule("one-too-many")).is_err(),
        "store unbounded"
    );
}
