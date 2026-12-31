use std::collections::HashSet;
use wreck_graph::{
    build_candidate, classify, ChangeIndex, ChangeView, FileChange, Policy, PolicyRule,
};
use wreck_protocol::ConflictKind;

fn fc(path: &str, added: Vec<(u32, u32)>) -> FileChange {
    FileChange {
        path: path.into(),
        added,
        removed: vec![],
    }
}
fn view(id: &str) -> ChangeView {
    ChangeView {
        change_id: id.into(),
        ..Default::default()
    }
}
fn policy() -> Policy {
    Policy {
        rules: vec![PolicyRule {
            id: "R1".into(),
            forbidden_contract: "auth.error-semantics".into(),
            reason: "forbidden".into(),
            file_patterns: vec!["src/auth_err*".into()],
        }],
    }
}

#[test]
fn valid_semantics_preserved() {
    let mut a = view("change-a");
    a.files = vec![fc("src/auth.rs", vec![(10, 40)])];
    let mut b = view("change-b");
    b.files = vec![fc("src/auth.rs", vec![(50, 80)])];
    assert!(classify(&a, &b, &HashSet::new(), &policy()).is_empty());
    let (accepted, rejected) = build_candidate(vec![a.clone(), b], &HashSet::new(), &policy());
    assert_eq!(accepted, vec!["change-a", "change-b"]);
    assert!(rejected.is_empty());
    let idx = ChangeIndex::build(&[a]);
    assert_eq!(idx.by_file["src/auth.rs"], vec!["change-a"]);
}

#[test]
fn path_normalization_policy_and_textual() {
    for path in [
        "./src/auth_err.rs",
        "src//auth_err.rs",
        "src/x/../auth_err.rs",
        "src\\auth_err.rs",
    ] {
        let mut a = view("change-a");
        a.files = vec![fc(path, vec![(1, 2)])];
        let c = classify(&a, &view("change-b"), &HashSet::new(), &policy());
        assert!(
            c.iter().any(|x| x.kind == ConflictKind::Policy),
            "path {path} bypassed policy: {c:?}"
        );
    }
    let mut a = view("change-a");
    a.files = vec![fc("./src/a.rs", vec![(1, 10)])];
    let mut b = view("change-b");
    b.files = vec![fc("src/a.rs", vec![(5, 6)])];
    let c = classify(&a, &b, &HashSet::new(), &Policy::default());
    assert!(
        c.iter().any(|x| x.kind == ConflictKind::Textual),
        "same file via ./ missed textual: {c:?}"
    );
}

#[test]
fn padded_invisible_identity_evasion() {
    // Padded contract still touches the forbidden contract.
    let mut a = view("change-a");
    a.contracts = vec![" auth.error-semantics".into()];
    let c = classify(&a, &view("change-b"), &HashSet::new(), &policy());
    assert!(c.iter().any(|x| x.kind == ConflictKind::Policy), "{c:?}");
    // Invisible-suffixed invariant is the same invariant.
    let mut a = view("change-a");
    a.invariants = vec!["AUTH-03\u{200b}".into()];
    let mut b = view("change-b");
    b.invariants = vec!["AUTH-03".into()];
    let c = classify(&a, &b, &HashSet::new(), &Policy::default());
    assert!(c.iter().any(|x| x.kind == ConflictKind::Semantic), "{c:?}");
    // Padded dependency still depends on the unmerged change.
    let mut a = view("change-a");
    a.dependencies = vec![" change-b".into()];
    let c = classify(&a, &view("change-b"), &HashSet::new(), &Policy::default());
    assert!(
        c.iter().any(|x| x.kind == ConflictKind::Dependency),
        "{c:?}"
    );
}

#[test]
fn range_overlap_not_quadratic() {
    let n = 300_000u32;
    let mut a = view("change-a");
    a.files = vec![fc(
        "src/big.rs",
        (0..n).map(|i| (i * 4 + 1, i * 4 + 2)).collect(),
    )];
    let mut b = view("change-b");
    b.files = vec![fc(
        "src/big.rs",
        (0..n).map(|i| (i * 4 + 3, i * 4 + 4)).collect(),
    )];
    let c = classify(&a, &b, &HashSet::new(), &Policy::default());
    assert!(c.is_empty(), "disjoint ranges conflicted: {c:?}");
    // And a single real overlap is still found.
    b.files[0].added.push((2, 2));
    let c = classify(&a, &b, &HashSet::new(), &Policy::default());
    assert!(c.iter().any(|x| x.kind == ConflictKind::Textual));
}

#[test]
fn unknown_fields_rejected_on_deserialize() {
    let typo = r#"{"change_id":"c1","files":[],"symbols":[],"invariant":["AUTH-03"],
        "invariants":[],"contracts":[],"dependencies":[]}"#;
    assert!(
        serde_json::from_str::<ChangeView>(typo).is_err(),
        "typo'd field silently dropped"
    );
    assert!(serde_json::from_str::<FileChange>(
        r#"{"path":"a.rs","added":[],"removed":[],"addd":[[1,2]]}"#
    )
    .is_err());
    assert!(serde_json::from_str::<PolicyRule>(
        r#"{"id":"R","forbidden_contract":"c","reason":"r","file_pattern":["src/*"]}"#
    )
    .is_err());
}

#[test]
fn conflict_detail_bounded_and_rules_deduped() {
    let rule = PolicyRule {
        id: "R1".into(),
        forbidden_contract: "auth.error-semantics".into(),
        reason: format!("{}\u{202e}", "x".repeat(5000)),
        file_patterns: vec![],
    };
    let pol = Policy {
        rules: vec![rule.clone(), rule],
    };
    let mut a = view("change-a");
    a.contracts = vec!["auth.error-semantics".into()];
    let c = classify(&a, &view("change-b"), &HashSet::new(), &pol);
    let policy_conflicts: Vec<_> = c
        .iter()
        .filter(|x| x.kind == ConflictKind::Policy)
        .collect();
    assert_eq!(
        policy_conflicts.len(),
        1,
        "duplicate rules duplicated: {c:?}"
    );
    assert!(
        policy_conflicts[0].detail.len() <= 512,
        "detail {} chars",
        policy_conflicts[0].detail.len()
    );
    assert!(!policy_conflicts[0].detail.contains('\u{202e}'));
}
