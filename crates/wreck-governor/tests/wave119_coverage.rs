use std::collections::HashSet;
use wreck_governor::{DecideOutcome, Governor, MergePort};
use wreck_graph::{ChangeView, FileChange, Policy, PolicyRule};
use wreck_protocol::{
    ChangeClaim, ChangeStatus, Claim, ClaimKind, Evidence, EvidenceKind, ScopeItem, Sha, Verdict,
};

struct FakeMerger;
impl MergePort for FakeMerger {
    fn merge(&self, _c: &ChangeClaim) -> Result<Sha, String> {
        Sha::new(&"f".repeat(40))
    }
    fn name(&self) -> &str {
        "fake"
    }
}
fn policy() -> Policy {
    Policy {
        rules: vec![PolicyRule {
            id: "CANON-31".into(),
            forbidden_contract: "auth.error-semantics".into(),
            reason: "C-17".into(),
            file_patterns: vec![],
        }],
    }
}
fn gov() -> Governor {
    Governor::new(
        policy(),
        b"test-key-32-bytes-long-padding!!".to_vec(),
        "governor-test",
    )
}
fn mk(id: &str, path: &str) -> (ChangeClaim, ChangeView) {
    let mut c = ChangeClaim::propose(
        id,
        "agent-1",
        "task-1",
        Sha::new(&"a".repeat(40)).unwrap(),
        Sha::new(&"b".repeat(40)).unwrap(),
        "test",
    )
    .unwrap();
    c.scope = vec![ScopeItem::File { path: path.into() }];
    c.claims.push(Claim {
        id: "C1".into(),
        statement: "safe".into(),
        kind: ClaimKind::PreservesApi,
    });
    c.evidence.push(Evidence {
        id: "C1-E1".into(),
        kind: EvidenceKind::Test,
        reference: "C1: test 184".into(),
        digest: "sha256:abc".into(),
    });
    let mut v = ChangeView::from_scope(id, &c.scope);
    v.files = vec![FileChange {
        path: path.into(),
        added: vec![(1, 10)],
        removed: vec![],
    }];
    (c, v)
}
const TS: &str = "2026-10-08T22:00:00Z";

#[test]
fn valid_semantics_preserved_wave119() {
    let mut g = gov();
    let (mut c, v) = mk("w-119a", "src/foo.rs");
    let d = g
        .evaluate(&mut c, &v, &[], &HashSet::new(), &FakeMerger, TS)
        .unwrap();
    assert!(matches!(d.verdict, Verdict::Accept));
    assert_eq!(c.status, ChangeStatus::Merged);
    assert_eq!(g.decisions_sealed(), 1);
}

#[test]
fn evidence_for_other_claim_does_not_cover_wave119() {
    let mut g = gov();
    let (mut c, v) = mk("w-119b", "src/foo.rs");
    // The only evidence is linked to C2; claim C1 has none.
    c.evidence[0].id = "C2-E1".into();
    c.evidence[0].reference = "C2: test 184".into();
    match g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap() {
        DecideOutcome::Decided(rec) => {
            assert!(
                matches!(rec.verdict, Verdict::Reject { .. }),
                "{:?}",
                rec.verdict
            );
        }
        DecideOutcome::AcceptPending { .. } => panic!("uncovered claim accepted"),
    }
}

#[test]
fn empty_claims_and_duplicates_rejected_wave119() {
    let mut g = gov();
    let (mut c, v) = mk("w-119c", "src/foo.rs");
    c.claims.clear(); // evidence remains: claimless alone must reject
    match g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap() {
        DecideOutcome::Decided(rec) => {
            assert!(
                matches!(rec.verdict, Verdict::Reject { .. }),
                "{:?}",
                rec.verdict
            );
        }
        DecideOutcome::AcceptPending { .. } => panic!("claimless change accepted"),
    }
    // Duplicate claim ids make evidence linkage ambiguous.
    let mut g = gov();
    let (mut c, v) = mk("w-119d", "src/foo.rs");
    c.claims.push(c.claims[0].clone());
    match g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap() {
        DecideOutcome::Decided(rec) => {
            assert!(
                matches!(rec.verdict, Verdict::Reject { .. }),
                "{:?}",
                rec.verdict
            );
        }
        DecideOutcome::AcceptPending { .. } => panic!("duplicate claim ids accepted"),
    }
}

#[test]
fn view_identity_and_self_dependency_wave119() {
    // Measured view belongs to a different change than the claim.
    let mut g = gov();
    let (mut c, mut v) = mk("w-119e", "src/foo.rs");
    v.change_id = "w-other".into();
    assert!(
        g.decide(&mut c, &v, &[], &HashSet::new(), TS).is_err(),
        "mismatched view accepted"
    );
    // A change depending on itself can never unblock: reject, not Blocked.
    let mut g = gov();
    let (mut c, mut v) = mk("w-119f", "src/foo.rs");
    v.dependencies = vec!["w-119f".into()];
    match g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap() {
        DecideOutcome::Decided(rec) => {
            assert!(
                matches!(rec.verdict, Verdict::Reject { .. }),
                "{:?}",
                rec.verdict
            );
        }
        DecideOutcome::AcceptPending { .. } => panic!("self-dependency accepted"),
    }
}

#[test]
fn scope_path_normalization_and_traversal_wave119() {
    // "./src/foo.rs" measured vs "src/foo.rs" declared is the same file.
    let mut g = gov();
    let (mut c, mut v) = mk("w-119g", "src/foo.rs");
    v.files[0].path = "./src/foo.rs".into();
    match g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap() {
        DecideOutcome::AcceptPending { .. } => {}
        DecideOutcome::Decided(rec) => panic!("normalized path rejected: {:?}", rec.verdict),
    }
    // Traversal paths are never in scope, even when declared verbatim.
    let mut g = gov();
    let (mut c, v) = mk("w-119h", "../secret.rs");
    match g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap() {
        DecideOutcome::Decided(rec) => {
            assert!(
                matches!(rec.verdict, Verdict::Reject { .. }),
                "{:?}",
                rec.verdict
            );
        }
        DecideOutcome::AcceptPending { .. } => panic!("traversal path accepted"),
    }
}

#[test]
fn seal_key_and_actor_identity_wave119() {
    // Empty / trivially short seal keys must not seal decisions.
    for key in [Vec::new(), b"short".to_vec()] {
        let mut g = Governor::new(policy(), key, "governor-test");
        let (mut c, v) = mk("w-119i", "src/foo.rs");
        assert!(
            g.evaluate(&mut c, &v, &[], &HashSet::new(), &FakeMerger, TS)
                .is_err(),
            "weak seal key accepted"
        );
    }
    // Bidi/invisible actor identities must not seal.
    let mut g = Governor::new(
        policy(),
        b"test-key-32-bytes-long-padding!!".to_vec(),
        "gov\u{202e}ernor",
    );
    let (mut c, v) = mk("w-119j", "src/foo.rs");
    assert!(
        g.evaluate(&mut c, &v, &[], &HashSet::new(), &FakeMerger, TS)
            .is_err(),
        "bidi actor accepted"
    );
}
