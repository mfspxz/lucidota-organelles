use std::collections::HashSet;
use wreck_graph::{
    build_candidate, classify, ChangeIndex, ChangeView, FileChange, Policy, PolicyRule, SkippedFile,
};
use wreck_protocol::{ConflictKind, ScopeItem};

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
            id: "CANON-31".into(),
            forbidden_contract: "auth.error-semantics".into(),
            reason: "contract prohibits mutation".into(),
            file_patterns: vec!["src/auth_err*".into()],
        }],
    }
}

#[test]
fn valid_semantics_preserved() {
    let mut a = view("change-a");
    a.files = vec![fc("src/auth.rs", vec![(10, 40)])];
    a.invariants = vec!["AUTH-03".into()];
    let mut b = view("change-b");
    b.files = vec![fc("src/auth.rs", vec![(50, 80)])];
    b.dependencies = vec!["change-a".into()];
    // Disjoint regions compatible; dependency satisfied once a is merged.
    let mut merged = HashSet::new();
    merged.insert("change-a".to_string());
    assert!(classify(&a, &b, &merged, &policy()).is_empty());
    let (accepted, rejected) = build_candidate(vec![a.clone(), b], &HashSet::new(), &policy());
    assert_eq!(accepted, vec!["change-a", "change-b"]);
    assert!(rejected.is_empty());
    let idx = ChangeIndex::build(&[a]);
    assert_eq!(idx.by_file["src/auth.rs"], vec!["change-a"]);
}

#[test]
fn candidate_builder_measures_file_patterns() {
    // Undeclared contract, but the diff touches the forbidden file:
    // classify flags it, so the builder must not accept it either.
    let mut d = view("change-d");
    d.files = vec![fc("src/auth_err.rs", vec![(1, 20)])];
    assert!(classify(&d, &view("change-x"), &HashSet::new(), &policy())
        .iter()
        .any(|c| c.kind == ConflictKind::Policy));
    let (accepted, rejected) = build_candidate(vec![d], &HashSet::new(), &policy());
    assert!(accepted.is_empty(), "builder accepted measured violation");
    assert_eq!(rejected.len(), 1);
    assert!(rejected[0].1.iter().any(|c| c.kind == ConflictKind::Policy));
}

#[test]
fn skipped_files_are_measured_for_policy() {
    // A forbidden file the adapter skipped measuring (oversized) is
    // still touched by the change; skipping must not bypass policy.
    let mut d = view("change-d");
    d.skipped = vec![SkippedFile {
        path: "src/auth_err.rs".into(),
        reason: "oversized content skipped".into(),
    }];
    assert!(
        classify(&d, &view("change-x"), &HashSet::new(), &policy())
            .iter()
            .any(|c| c.kind == ConflictKind::Policy),
        "skipped forbidden file bypassed measured policy"
    );
    let (accepted, rejected) = build_candidate(vec![d], &HashSet::new(), &policy());
    assert!(accepted.is_empty());
    assert_eq!(rejected.len(), 1);
}

#[test]
fn duplicate_and_blank_change_ids_rejected_by_builder() {
    let mut a1 = view("change-a");
    a1.files = vec![fc("src/a.rs", vec![(1, 5)])];
    let mut a2 = view("change-a");
    a2.files = vec![fc("src/b.rs", vec![(1, 5)])];
    let blank = view("  ");
    let (accepted, rejected) =
        build_candidate(vec![a1, a2, blank], &HashSet::new(), &Policy::default());
    assert_eq!(accepted, vec!["change-a"], "same identity accepted twice");
    assert_eq!(
        rejected.len(),
        2,
        "duplicate + blank must both reject: {rejected:?}"
    );
}

#[test]
fn duplicate_entries_do_not_duplicate_conflicts() {
    let mut a = view("change-a");
    a.invariants = vec!["AUTH-03".into(), "AUTH-03".into()];
    a.files = vec![
        fc("src/auth.rs", vec![(10, 40)]),
        fc("src/auth.rs", vec![(10, 40)]),
    ];
    let mut b = view("change-b");
    b.invariants = vec!["AUTH-03".into()];
    b.files = vec![fc("src/auth.rs", vec![(30, 45)])];
    let c = classify(&a, &b, &HashSet::new(), &Policy::default());
    assert_eq!(
        c.iter().filter(|x| x.kind == ConflictKind::Textual).count(),
        1,
        "duplicate file entry duplicated textual conflict: {c:?}"
    );
    assert_eq!(
        c.iter()
            .filter(|x| x.kind == ConflictKind::Semantic)
            .count(),
        1,
        "duplicate invariant duplicated semantic conflict: {c:?}"
    );
    // from_scope dedups symbols/contracts like it already dedups files.
    let v = ChangeView::from_scope(
        "change-s",
        &[
            ScopeItem::Symbol { name: "f".into() },
            ScopeItem::Symbol { name: "f".into() },
            ScopeItem::Contract { id: "c1".into() },
            ScopeItem::Contract { id: "c1".into() },
        ],
    );
    assert_eq!(v.symbols, vec!["f"]);
    assert_eq!(v.contracts, vec!["c1"]);
}

#[test]
fn inverted_and_zero_ranges_do_not_overlap() {
    let mut a = view("change-a");
    a.files = vec![fc("src/auth.rs", vec![(40, 10)])]; // inverted: empty range
    let mut b = view("change-b");
    b.files = vec![fc("src/auth.rs", vec![(5, 45)])];
    assert!(
        !classify(&a, &b, &HashSet::new(), &Policy::default())
            .iter()
            .any(|c| c.kind == ConflictKind::Textual),
        "inverted range phantom-overlapped"
    );
    // Line numbers are 1-indexed: (0,0) is not a real line.
    a.files = vec![fc("src/auth.rs", vec![(0, 0)])];
    b.files = vec![fc("src/auth.rs", vec![(0, 5)])];
    assert!(
        !classify(&a, &b, &HashSet::new(), &Policy::default())
            .iter()
            .any(|c| c.kind == ConflictKind::Textual),
        "zero line phantom-overlapped"
    );
    // A genuine 1-indexed overlap still conflicts.
    a.files = vec![fc("src/auth.rs", vec![(1, 1)])];
    b.files = vec![fc("src/auth.rs", vec![(1, 2)])];
    assert!(classify(&a, &b, &HashSet::new(), &Policy::default())
        .iter()
        .any(|c| c.kind == ConflictKind::Textual));
}
