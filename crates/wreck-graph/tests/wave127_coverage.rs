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
fn valid_semantics_preserved() {
    let mut a = view("change-a");
    a.files = vec![fc("src/auth.rs", vec![(10, 40)])];
    let mut b = view("change-b");
    b.files = vec![fc("src/auth.rs", vec![(50, 80)])];
    assert!(classify(&a, &b, &HashSet::new(), &Policy::default()).is_empty());
    let (accepted, rejected) = build_candidate(vec![a, b], &HashSet::new(), &Policy::default());
    assert_eq!(accepted, vec!["change-a", "change-b"]);
    assert!(rejected.is_empty());
}

#[test]
fn guard_range_edges_and_self_dependency() {
    // Adjacent ranges do not overlap; u32::MAX ends do not wrap.
    let mut a = view("change-a");
    a.files = vec![fc("src/a.rs", vec![(1, 2), (u32::MAX - 1, u32::MAX)])];
    let mut b = view("change-b");
    b.files = vec![fc("src/a.rs", vec![(3, 4)])];
    assert!(classify(&a, &b, &HashSet::new(), &Policy::default()).is_empty());
    b.files = vec![fc("src/a.rs", vec![(u32::MAX, u32::MAX)])];
    assert!(classify(&a, &b, &HashSet::new(), &Policy::default())
        .iter()
        .any(|c| c.kind == ConflictKind::Textual));
    // Self-dependency is rejected, duplicate deps report once.
    let mut c = view("change-c");
    c.dependencies = vec!["change-c".into(), "change-c".into()];
    let (accepted, rejected) = build_candidate(vec![c], &HashSet::new(), &Policy::default());
    assert!(accepted.is_empty());
    assert_eq!(
        rejected[0]
            .1
            .iter()
            .filter(|x| x.kind == ConflictKind::Dependency)
            .count(),
        1
    );
    assert!(file_matches_patterns("src/anything.rs", &["*".into()]));
}

#[test]
fn blank_canonical_identities_do_not_match() {
    // Blank/padded-to-empty invariants, symbols and contracts
    // phantom-matched each other (and a blank forbidden contract).
    let mut a = view("change-a");
    a.invariants = vec!["".into()];
    a.symbols = vec![" ".into()];
    a.contracts = vec!["".into()];
    let mut b = view("change-b");
    b.invariants = vec![" ".into()];
    b.symbols = vec!["".into()];
    let policy = Policy {
        rules: vec![PolicyRule {
            id: "R1".into(),
            forbidden_contract: "".into(),
            reason: "blank".into(),
            file_patterns: vec![],
        }],
    };
    let c = classify(&a, &b, &HashSet::new(), &policy);
    assert!(c.is_empty(), "blank identities conflicted: {c:?}");
    let mut d = view("");
    d.dependencies = vec!["".into()];
    let c = classify(&d, &view(""), &HashSet::new(), &Policy::default());
    assert!(
        !c.iter().any(|x| x.kind == ConflictKind::Dependency),
        "{c:?}"
    );
}

#[test]
fn from_scope_and_index_use_canonical_identities() {
    let scope = vec![
        ScopeItem::Symbol {
            name: " sym ".into(),
        },
        ScopeItem::Symbol {
            name: "sym\u{200b}".into(),
        },
        ScopeItem::Contract { id: " c1 ".into() },
        ScopeItem::Contract {
            id: "c1\u{fe0f}".into(),
        },
        ScopeItem::File {
            path: "./src/a.rs".into(),
        },
        ScopeItem::File {
            path: "src/a.rs".into(),
        },
    ];
    let v = ChangeView::from_scope("change-a", &scope);
    assert_eq!(v.symbols.len(), 1, "{:?}", v.symbols);
    assert_eq!(v.contracts.len(), 1, "{:?}", v.contracts);
    assert_eq!(v.files.len(), 1);
    let mut a = view("change-a");
    a.symbols = vec![" sym".into()];
    a.invariants = vec![" INV".into()];
    let mut b = view("change-b");
    b.symbols = vec!["sym\u{fe0f}".into()];
    b.invariants = vec!["INV".into()];
    let idx = ChangeIndex::build(&[a, b]);
    assert_eq!(
        idx.by_symbol.get("sym").map(|v| v.len()),
        Some(2),
        "{:?}",
        idx.by_symbol
    );
    assert_eq!(
        idx.by_invariant.get("INV").map(|v| v.len()),
        Some(2),
        "{:?}",
        idx.by_invariant
    );
}

#[test]
fn extended_invisible_identities_and_change_id_rejected() {
    let mut a = view("change-a");
    a.invariants = vec!["INV\u{fe0f}".into()];
    let mut b = view("change-b");
    b.invariants = vec!["INV".into()];
    assert!(
        classify(&a, &b, &HashSet::new(), &Policy::default())
            .iter()
            .any(|c| c.kind == ConflictKind::Semantic),
        "variation-selector invariant evaded semantic check"
    );
    for bad in ["chg\u{3164}", "chg\u{e0041}", "chg\u{1}", "chg\u{2800}"] {
        let (accepted, rejected) =
            build_candidate(vec![view(bad)], &HashSet::new(), &Policy::default());
        assert!(accepted.is_empty(), "change_id {bad:?} accepted");
        assert_eq!(rejected.len(), 1);
    }
}

#[test]
fn policy_patterns_canonicalized() {
    for pattern in [
        " src/auth_err* ",
        "src/auth_err\u{fe0f}*",
        "./src/auth_err*",
        "src\\auth_err*",
    ] {
        assert!(
            file_matches_patterns("src/auth_err.rs", &[pattern.into()]),
            "pattern {pattern:?} did not match"
        );
    }
    assert!(!file_matches_patterns("src/auth.rs", &["".into()]));
    assert!(!file_matches_patterns("", &["".into()]));
}
