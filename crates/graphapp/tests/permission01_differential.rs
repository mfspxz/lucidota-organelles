//! PERMISSION-01 cross-tree differential harness (Fix 0, step 4).
//!
//! Identical file in kernel-bench/graphapp/tests/ and the converged
//! OPERATION-LOUISIANA graphapp/tests/. Runs a fixed corpus through
//! the Governor under an enforcing policy and fingerprints every
//! sealed decision digest in journal order, plus each journal head
//! digest. The expected fingerprints were produced by the
//! kernel-bench (verified artefact) run; the converged run must
//! reproduce them byte-for-byte.

use graphapp::merge::{
    EvidenceClass, EvidenceRef, Governor, GovernorPolicy, Grant, GrantScope, GraphSnapshot,
    MergeKind, MergeProposal, NodeSnapshot, PermissionClass, ProposalPayload, PropositionContext,
    Verdict,
};
use graphapp::selfcorrect::ScGraph;
use graphapp::sha256::sha256;
use std::collections::BTreeSet;

const ISSUER: u32 = 1;
// Filled from the kernel-bench run of this harness.
const EXPECTED_A: &str = "4c2a8be1e23494363c024e40a6681a827e42012827ea15cb5061a35834c36207";
const EXPECTED_B: &str = "2f8e3abd1e7a9fbe396990fc23094a6631fcb6e98da5ec2f0eadad02b99d9acc";
const EXPECTED_C: &str = "7468d8c7eb62739ec688f292684b66a5c0c7809ac03e98f931f78b32bad6fecd";

fn ext_refs(n: u8, seed: u8) -> Vec<EvidenceRef> {
    (0..n)
        .map(|i| EvidenceRef {
            digest: sha256(&[seed, i]),
            class: EvidenceClass::External,
        })
        .collect()
}

fn small_graph() -> ScGraph {
    let mut g = ScGraph {
        n: 5,
        is_evidence: vec![true, true, false, false, false],
        evidence_value: vec![10, 20, 0, 0, 0],
        layer: vec![0, 0, 1, 1, 2],
        deps: vec![vec![], vec![], vec![0], vec![1], vec![2]],
        dependents: Vec::new(),
    };
    g.finalize();
    g
}

fn no_digests() -> BTreeSet<[u8; 32]> {
    BTreeSet::new()
}

fn enforcing_policy() -> GovernorPolicy {
    GovernorPolicy {
        enforce_permissions: true,
        ..Default::default()
    }
}

fn grant(
    subject: u32,
    class: PermissionClass,
    scope: GrantScope,
    context: PropositionContext,
    issued_at: u64,
) -> Grant {
    Grant::new(
        subject, class, scope, context, ISSUER, issued_at, None, None,
    )
}

fn correct(
    proposer: u32,
    target: u32,
    value: i64,
    base_version: u64,
    refs: Vec<EvidenceRef>,
) -> MergeProposal {
    MergeProposal::new(
        proposer,
        MergeKind::CorrectEvidence,
        target,
        PropositionContext::default(),
        ProposalPayload::SetValue { new_value: value },
        base_version,
        None,
        refs,
        Vec::new(),
    )
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Fingerprint: sha256 over every sealed decision digest in journal
/// order, then the journal head digest.
fn fingerprint(gov: &Governor) -> (String, usize) {
    let mut acc = Vec::new();
    for d in gov.journal().decisions() {
        acc.extend_from_slice(&d.digest);
    }
    acc.extend_from_slice(&gov.journal().head_digest());
    (hex(&sha256(&acc)), gov.journal().decisions().len())
}

fn drain(gov: &mut Governor, snap: &GraphSnapshot, from: u64) {
    for round in from..from + 6 {
        let ds = gov.select(round, snap, &no_digests());
        for d in &ds {
            if d.verdict == Verdict::Accept {
                gov.mark_applied(round, &d.proposal_id);
            }
        }
    }
}

/// Governor A: refusals (ungranted / wrong class / expired /
/// revoked), an acceptance, context equivalence, a supersession
/// pair, and the §3 cycle arm (a gate-refused member inside a
/// dependency cycle; its dependents must still reach decisions).
fn governor_a() -> Governor {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut policy = enforcing_policy();
    policy.authority = vec![(7, 10), (9, 1), (8, 5), (5, 3)];
    let mut gov = Governor::new(policy);
    let ctx = PropositionContext::default();

    let qe = grant(
        9,
        PermissionClass::QueryExpansion,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    let expired = Grant::new(
        5,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        ctx,
        ISSUER,
        1,
        Some(2),
        None,
    );
    let good = grant(
        7,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    let cp = grant(
        8,
        PermissionClass::CanonicalPromotion,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    gov.issue_grant(1, qe.clone());
    gov.issue_grant(1, expired.clone());
    gov.issue_grant(1, good.clone());
    gov.issue_grant(1, cp.clone());

    let p_none = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    let p_qe = correct(9, 0, 222, 0, ext_refs(1, 0xB2)).with_grant_ref(Some(qe.grant_id));
    let p_exp = correct(5, 1, 333, 0, ext_refs(1, 0xC3)).with_grant_ref(Some(expired.grant_id));
    gov.submit(2, p_none);
    gov.submit(2, p_qe);
    gov.submit(3, p_exp);
    drain(&mut gov, &snap, 3);

    let p_ok = correct(7, 0, 111, 0, ext_refs(1, 0xA1)).with_grant_ref(Some(good.grant_id));
    gov.submit(4, p_ok);
    drain(&mut gov, &snap, 4);

    // Revocation epoch.
    gov.revoke_grant(5, &cp.grant_id);
    let promo = MergeProposal::new(
        8,
        MergeKind::PromoteOpinion,
        1,
        ctx,
        ProposalPayload::SetValue { new_value: 5 },
        0,
        None,
        Vec::new(),
        Vec::new(),
    )
    .with_grant_ref(Some(cp.grant_id));
    gov.submit(6, promo);
    let bare = correct(9, 1, 222, 0, ext_refs(1, 0xB2));
    gov.submit(6, bare);
    drain(&mut gov, &snap, 6);

    // Context equivalence: grant for window 1, proposal in window 2
    // refused; same grant in window 1 accepted.
    let w1 = PropositionContext {
        time_window: 1,
        ..Default::default()
    };
    let w2 = PropositionContext {
        time_window: 2,
        ..Default::default()
    };
    let gw = grant(
        7,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        w1,
        1,
    );
    gov.issue_grant(7, gw.clone());
    let wrong = MergeProposal::new(
        7,
        MergeKind::CorrectEvidence,
        0,
        w2,
        ProposalPayload::SetValue { new_value: 111 },
        0,
        None,
        ext_refs(1, 0xA1),
        Vec::new(),
    )
    .with_grant_ref(Some(gw.grant_id));
    let right = MergeProposal::new(
        7,
        MergeKind::CorrectEvidence,
        0,
        w1,
        ProposalPayload::SetValue { new_value: 111 },
        0,
        None,
        ext_refs(1, 0xA1),
        Vec::new(),
    )
    .with_grant_ref(Some(gw.grant_id));
    gov.submit(8, wrong);
    gov.submit(8, right);
    drain(&mut gov, &snap, 8);

    // Supersession pair, both granted.
    let g8 = grant(
        8,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    gov.issue_grant(9, g8.clone());
    let s1 = correct(7, 0, 100, 0, ext_refs(1, 0x11)).with_grant_ref(Some(good.grant_id));
    let s2 = MergeProposal::new(
        8,
        MergeKind::CorrectEvidence,
        0,
        ctx,
        ProposalPayload::SetValue { new_value: 999 },
        0,
        Some(s1.proposal_id),
        ext_refs(1, 0x55),
        Vec::new(),
    )
    .with_grant_ref(Some(g8.grant_id));
    gov.submit(9, s1);
    gov.submit(9, s2);
    drain(&mut gov, &snap, 9);

    // §3 cycle arm: c2 is gate-refused (no grant); c1 (granted)
    // depends on c2; c3 (granted) depends on c1; c1 and c2 also
    // form a dependency cycle. The refused set must prune c2 from
    // cycle contention so c1 and c3 reach decisions.
    let c2 = correct(9, 1, 700, 0, ext_refs(1, 0xC2));
    let c1 = MergeProposal::new(
        7,
        MergeKind::CorrectEvidence,
        0,
        ctx,
        ProposalPayload::SetValue { new_value: 701 },
        0,
        None,
        ext_refs(1, 0xC1),
        vec![c2.proposal_id],
    )
    .with_grant_ref(Some(good.grant_id));
    let c2 = MergeProposal::new(
        9,
        MergeKind::CorrectEvidence,
        1,
        ctx,
        ProposalPayload::SetValue { new_value: 700 },
        0,
        None,
        ext_refs(1, 0xC2),
        vec![c1.proposal_id],
    );
    let c3 = MergeProposal::new(
        7,
        MergeKind::CorrectEvidence,
        2,
        ctx,
        ProposalPayload::SetValue { new_value: 702 },
        0,
        None,
        ext_refs(1, 0xC3),
        vec![c1.proposal_id],
    )
    .with_grant_ref(Some(good.grant_id));
    gov.submit(10, c1.clone());
    gov.submit(10, c2.clone());
    gov.submit(10, c3.clone());
    drain(&mut gov, &snap, 10);
    // §3 semantics, as measured on the kernel-bench artefact: the
    // gate-refused cycle member (c2) is pruned from cycle
    // contention, so the cycle resolves — c2 is Reject
    // {PERMISSION-01} and its dependents receive sealed Blocked
    // decisions naming it, instead of the cycle hanging undecided.
    // (Blocked proposals still report is_pending: a Blocked
    // decision is sealed but the proposal stays live for
    // unblocking. The assertion is on sealed decisions existing.)
    let d2 = gov
        .journal()
        .decision_for(&c2.proposal_id)
        .expect("c2 decided");
    assert!(
        matches!(&d2.verdict, Verdict::Reject { rule, .. } if rule == "PERMISSION-01"),
        "c2 refused at PERMISSION-01, got {:?}",
        d2.verdict
    );
    for (name, p) in [("c1", &c1), ("c3", &c3)] {
        let d = gov
            .journal()
            .decision_for(&p.proposal_id)
            .unwrap_or_else(|| panic!("{name} has a sealed decision"));
        assert!(
            matches!(d.verdict, Verdict::Blocked { .. }),
            "{name} is Blocked by the refused dep, got {:?}",
            d.verdict
        );
    }
    gov
}

/// Governor B: no-silent-widening on an effect-wired target, plus
/// the honest declared-Execution arm.
fn governor_b() -> Governor {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut policy = enforcing_policy();
    policy.effect_wired_targets = vec![3];
    let mut gov = Governor::new(policy);
    let ctx = PropositionContext::default();
    let li = grant(
        7,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    let ec = grant(
        7,
        PermissionClass::Execution,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    gov.issue_grant(1, li.clone());
    gov.issue_grant(1, ec.clone());
    let base = MergeProposal::new(
        7,
        MergeKind::SetConclusion,
        3,
        ctx,
        ProposalPayload::SetValue { new_value: 77 },
        0,
        None,
        Vec::new(),
        Vec::new(),
    );
    let widening = base.clone().with_grant_ref(Some(li.grant_id));
    gov.submit(2, widening);
    drain(&mut gov, &snap, 2);
    let declared = base
        .with_permission_class(PermissionClass::Execution)
        .with_grant_ref(Some(ec.grant_id));
    gov.submit(3, declared);
    drain(&mut gov, &snap, 3);
    gov
}

/// Governor C: meet-inheritance over a hand-built snapshot.
fn governor_c() -> Governor {
    let snap = GraphSnapshot {
        nodes: vec![
            NodeSnapshot {
                value: 10,
                version: 0,
                deps: vec![],
            },
            NodeSnapshot {
                value: 20,
                version: 0,
                deps: vec![],
            },
            NodeSnapshot {
                value: 0,
                version: 0,
                deps: vec![0, 1],
            },
            NodeSnapshot {
                value: 0,
                version: 0,
                deps: vec![1],
            },
        ],
    };
    let mut gov = Governor::new(enforcing_policy());
    let ctx = PropositionContext::default();
    for (node, class) in [
        (0, PermissionClass::LogicalInference),
        (1, PermissionClass::LogicalInference),
        (1, PermissionClass::CanonicalPromotion),
    ] {
        gov.issue_grant(
            1,
            Grant::new(
                42,
                class,
                GrantScope::Target(node),
                ctx,
                ISSUER,
                1,
                None,
                None,
            ),
        );
    }
    let promoter = grant(
        7,
        PermissionClass::CanonicalPromotion,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    gov.issue_grant(1, promoter.clone());
    let promote = |target: u32| {
        MergeProposal::new(
            7,
            MergeKind::PromoteOpinion,
            target,
            ctx,
            ProposalPayload::SetValue { new_value: 1 },
            0,
            None,
            Vec::new(),
            Vec::new(),
        )
        .with_grant_ref(Some(promoter.grant_id))
    };
    gov.submit(2, promote(2));
    gov.submit(2, promote(3));
    drain(&mut gov, &snap, 2);
    gov
}

#[test]
fn permission01_differential_fingerprints() {
    let (fa, na) = fingerprint(&governor_a());
    let (fb, nb) = fingerprint(&governor_b());
    let (fc, nc) = fingerprint(&governor_c());
    println!("DIFF-FINGERPRINT-A {fa} decisions={na}");
    println!("DIFF-FINGERPRINT-B {fb} decisions={nb}");
    println!("DIFF-FINGERPRINT-C {fc} decisions={nc}");
    assert_eq!(fa, EXPECTED_A, "governor A decision-chain fingerprint");
    assert_eq!(fb, EXPECTED_B, "governor B decision-chain fingerprint");
    assert_eq!(fc, EXPECTED_C, "governor C decision-chain fingerprint");
}
