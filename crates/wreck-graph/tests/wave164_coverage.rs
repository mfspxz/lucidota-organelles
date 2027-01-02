// Wave164: wreck-graph 29 -> 35. Composition: 1 guard + 5 defect.
use std::collections::HashSet;
use wreck_graph::{
    build_candidate, classify, file_matches_patterns, ChangeIndex, ChangeView, FileChange, Policy,
    PolicyRule,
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

#[test]
fn guard_valid_semantics_preserved() {
    let mut a = view("change-a");
    a.files = vec![fc("src/auth.rs", vec![(10, 40)])];
    a.invariants = vec!["AUTH-03".into()];
    let mut b = view("change-b");
    b.files = vec![fc("src/auth.rs", vec![(50, 80)])];
    assert!(classify(&a, &b, &HashSet::new(), &Policy::default()).is_empty());
    let (accepted, rejected) = build_candidate(vec![a, b], &HashSet::new(), &Policy::default());
    assert_eq!(accepted, vec!["change-a", "change-b"]);
    assert!(rejected.is_empty());
    assert!(file_matches_patterns(
        "src/auth_err.rs",
        &["src/auth_err*".into()]
    ));
}

#[test]
fn extended_invisible_identities_and_details() {
    // Variation selectors supplement (U+E0100..U+E01EF) evaded
    // canonical identity matching and leaked into conflict details.
    let mut a = view("change-a");
    a.invariants = vec!["INV\u{e0100}".into()];
    let mut b = view("change-b");
    b.invariants = vec!["INV".into()];
    let conflicts = classify(&a, &b, &HashSet::new(), &Policy::default());
    assert!(
        conflicts.iter().any(|c| c.kind == ConflictKind::Semantic),
        "E0100 invariant evaded semantic check: {conflicts:?}"
    );
    assert!(
        conflicts.iter().all(|c| !c.detail.contains('\u{e0100}')),
        "detail leaked invisible: {conflicts:?}"
    );
    for bad in ["chg\u{e0100}", "chg\u{e01ef}"] {
        let (accepted, rejected) =
            build_candidate(vec![view(bad)], &HashSet::new(), &Policy::default());
        assert!(accepted.is_empty(), "change_id {bad:?} accepted");
        assert_eq!(rejected.len(), 1);
    }
    let scope = vec![
        ScopeItem::Symbol {
            name: "sym\u{e0100}".into(),
        },
        ScopeItem::Symbol { name: "sym".into() },
    ];
    assert_eq!(ChangeView::from_scope("change-a", &scope).symbols.len(), 1);
}

#[test]
fn absolute_and_drive_paths_measure_same_file() {
    // The same repo file spelled absolute, drive-prefixed or with
    // a leading ./ measured as a different file: policy patterns
    // and textual overlap both missed it.
    for path in [
        "/src/auth_err.rs",
        "C:/src/auth_err.rs",
        "C:\\src\\auth_err.rs",
        "//src/auth_err.rs",
    ] {
        assert!(
            file_matches_patterns(path, &["src/auth_err*".into()]),
            "path {path:?} evaded policy pattern"
        );
    }
    let mut a = view("change-a");
    a.files = vec![fc("/src/auth.rs", vec![(10, 40)])];
    let mut b = view("change-b");
    b.files = vec![fc("src/auth.rs", vec![(20, 30)])];
    assert!(
        classify(&a, &b, &HashSet::new(), &Policy::default())
            .iter()
            .any(|c| c.kind == ConflictKind::Textual),
        "absolute/relative spelling hid textual overlap"
    );
    let idx = ChangeIndex::build(&[a, b]);
    assert_eq!(
        idx.by_file.get("src/auth.rs").map(|v| v.len()),
        Some(2),
        "index split one file: {:?}",
        idx.by_file
    );
}

#[test]
fn dependency_on_later_candidate_resolves() {
    // Greedy single pass in id order rejected a change whose
    // dependency was in the same candidate set but sorted after it,
    // even though the pair is compatible.
    let mut a = view("change-a");
    a.dependencies = vec!["change-z".into()];
    let z = view("change-z");
    let (accepted, rejected) = build_candidate(vec![a, z], &HashSet::new(), &Policy::default());
    assert_eq!(accepted, vec!["change-a", "change-z"]);
    assert!(rejected.is_empty(), "{rejected:?}");
    // A dependency cycle still rejects both, naming the dependency.
    let mut a = view("change-a");
    a.dependencies = vec!["change-b".into()];
    let mut b = view("change-b");
    b.dependencies = vec!["change-a".into()];
    let (accepted, rejected) = build_candidate(vec![a, b], &HashSet::new(), &Policy::default());
    assert!(accepted.is_empty());
    assert_eq!(rejected.len(), 2);
    assert!(rejected
        .iter()
        .all(|(_, cs)| cs.iter().any(|c| c.kind == ConflictKind::Dependency)));
}

#[test]
fn duplicate_policy_rules_do_not_duplicate_conflicts() {
    // Rules differing only in reason text (or pattern spelling)
    // each emitted a policy conflict for the same rule/contract.
    let mut a = view("change-a");
    a.contracts = vec!["auth.error-semantics".into()];
    let policy = Policy {
        rules: vec![
            PolicyRule {
                id: "R1".into(),
                forbidden_contract: "auth.error-semantics".into(),
                reason: "first wording".into(),
                file_patterns: vec![],
            },
            PolicyRule {
                id: "R1".into(),
                forbidden_contract: " auth.error-semantics\u{fe0f}".into(),
                reason: "second wording".into(),
                file_patterns: vec![],
            },
        ],
    };
    let conflicts = classify(&a, &view("change-b"), &HashSet::new(), &policy);
    assert_eq!(
        conflicts
            .iter()
            .filter(|c| c.kind == ConflictKind::Policy)
            .count(),
        1,
        "{conflicts:?}"
    );
    let (accepted, rejected) = build_candidate(vec![a], &HashSet::new(), &policy);
    assert!(accepted.is_empty());
    assert_eq!(
        rejected[0]
            .1
            .iter()
            .filter(|c| c.kind == ConflictKind::Policy)
            .count(),
        1,
        "{rejected:?}"
    );
}

#[test]
fn index_skips_blank_paths_and_dedups_views() {
    // Blank file paths entered the index under "" and a view
    // listed twice duplicated its change id in every bucket.
    let mut a = view("change-a");
    a.files = vec![fc("", vec![(1, 2)]), fc("src/a.rs", vec![(1, 2)])];
    a.symbols = vec!["sym".into(), " sym ".into()];
    let idx = ChangeIndex::build(&[a.clone(), a]);
    assert!(!idx.by_file.contains_key(""), "{:?}", idx.by_file);
    assert_eq!(idx.by_file["src/a.rs"], vec!["change-a"]);
    assert_eq!(idx.by_symbol["sym"], vec!["change-a"]);
}
