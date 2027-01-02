//! Wave154 coverage: valid semantics preserved + defect fixes (HOLD Jan1).
//! Typed crate: no manifest/CLI surface; shared checklist adapted.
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
fn reject_reason(out: DecideOutcome) -> String {
    match out {
        DecideOutcome::Decided(rec) => match rec.verdict {
            Verdict::Reject { reason, .. } => reason,
            v => panic!("expected Reject, got {v:?}"),
        },
        DecideOutcome::AcceptPending { .. } => panic!("expected Reject, got AcceptPending"),
    }
}
#[test]
fn valid_semantics_preserved_wave154() {
    let mut g = gov();
    let (mut c, v) = mk("w-154a", "src/foo.rs");
    let d = g
        .evaluate(&mut c, &v, &[], &HashSet::new(), &FakeMerger, TS)
        .unwrap();
    assert!(matches!(d.verdict, Verdict::Accept));
    assert_eq!(c.status, ChangeStatus::Merged);
    assert_eq!(g.decisions_sealed(), 1);
}
#[test]
fn extended_invisibles_echo_and_rejection() {
    for bad in ["gov\u{e0100}", "gov\u{3164}", "gov\u{2800}"] {
        let mut g = Governor::new(policy(), b"test-key-32-bytes-long-padding!!".to_vec(), bad);
        let (mut c, v) = mk("w-154b", "src/foo.rs");
        let e = g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap_err();
        assert!(e.contains("invisible"), "{bad:?}: {e}");
        assert!(
            !e.contains('\u{e0100}') && !e.contains('\u{3164}') && !e.contains('\u{2800}'),
            "leaked {e:?}"
        );
    }
    let mut g = gov();
    let (mut c, v) = mk("w-154c", "src/foo.rs");
    c.claims[0].id = "C1\u{e0100}".into();
    let r = reject_reason(g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap());
    assert!(r.contains("invisible") && !r.contains('\u{e0100}'), "{r:?}");
    let mut g = gov();
    let (mut c, v) = mk("w-154d", "src/foo.rs");
    c.evidence[0].digest = "sha256:abc\u{3164}".into();
    let r = reject_reason(g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap());
    assert!(r.contains("invisible") && !r.contains('\u{3164}'), "{r:?}");
}
#[test]
fn identity_shape_distinct() {
    for (bad, word) in [
        ("", "empty"),
        (" C1", "padded"),
        ("C1\u{2800}", "invisible"),
    ] {
        let mut g = gov();
        let (mut c, v) = mk("w-154e", "src/foo.rs");
        c.claims[0].id = bad.into();
        let r = reject_reason(g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap());
        assert!(r.contains("claim") && r.contains(word), "{bad:?}: {r}");
    }
    // Duplicate normalized declared scope paths were silently merged.
    let mut g = gov();
    let (mut c, v) = mk("w-154f", "src/foo.rs");
    c.scope.push(ScopeItem::File {
        path: "./src/foo.rs".into(),
    });
    let r = reject_reason(g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap());
    assert!(r.contains("duplicate") && r.contains("scope"), "{r}");
}
#[test]
fn core_unattached_evidence_other_claim() {
    // Evidence id-attached to C2 with a colon-free reference counted as
    // unattached and covered C1 as well.
    let mut g = gov();
    let (mut c, v) = mk("w-154g", "src/foo.rs");
    c.claims.push(Claim {
        id: "C2".into(),
        statement: "safe".into(),
        kind: ClaimKind::PreservesApi,
    });
    c.evidence[0].id = "C2-E1".into();
    c.evidence[0].reference = "test184".into();
    let r = reject_reason(g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap());
    assert!(r.contains("C1") && r.contains("evidence"), "{r}");
    // Genuinely unattached evidence still covers the whole change.
    let mut g = gov();
    let (mut c, v) = mk("w-154h", "src/foo.rs");
    c.evidence[0].id = "E1".into();
    c.evidence[0].reference = "test184".into();
    match g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap() {
        DecideOutcome::AcceptPending { .. } => {}
        DecideOutcome::Decided(rec) => panic!("unattached evidence rejected: {:?}", rec.verdict),
    }
}
#[test]
fn policy_rules_declared() {
    for rules in [
        vec![
            PolicyRule {
                id: "R1".into(),
                forbidden_contract: "a.b".into(),
                reason: "x".into(),
                file_patterns: vec![],
            },
            PolicyRule {
                id: "R1".into(),
                forbidden_contract: "c.d".into(),
                reason: "y".into(),
                file_patterns: vec![],
            },
        ],
        vec![PolicyRule {
            id: "R1".into(),
            forbidden_contract: "".into(),
            reason: "x".into(),
            file_patterns: vec![],
        }],
        vec![PolicyRule {
            id: "R1\u{e0100}".into(),
            forbidden_contract: "a.b".into(),
            reason: "x".into(),
            file_patterns: vec![],
        }],
        vec![PolicyRule {
            id: "R1".into(),
            forbidden_contract: "a.b".into(),
            reason: "x".into(),
            file_patterns: vec!["".into()],
        }],
    ] {
        let mut g = Governor::new(
            Policy { rules },
            b"test-key-32-bytes-long-padding!!".to_vec(),
            "governor-test",
        );
        let (mut c, v) = mk("w-154i", "src/foo.rs");
        let e = g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap_err();
        assert!(e.contains("policy rule"), "{e}");
        assert!(!e.contains('\u{e0100}'), "leaked {e:?}");
    }
}
#[test]
fn dependencies_declared() {
    for deps in [
        vec!["w-a".to_string(), "w-a".to_string()],
        vec!["".to_string()],
        vec!["w-a\u{3164}".to_string()],
        vec![" w-a".to_string()],
    ] {
        let mut g = gov();
        let (mut c, mut v) = mk("w-154j", "src/foo.rs");
        v.dependencies = deps;
        let e = g.decide(&mut c, &v, &[], &HashSet::new(), TS).unwrap_err();
        assert!(e.contains("dependency"), "{e}");
        assert!(!e.contains('\u{3164}'), "leaked {e:?}");
    }
}
