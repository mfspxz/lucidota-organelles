//! EPISTEMIC-AUTHORITY acceptance tests — EA-T1..EA-T7, named in
//! advance in `~/workspace/polymath-factory/EPISTEMIC-AUTHORITY.md`
//! §4.3. They extend the merge design's T1–T7 (which stand
//! unchanged in merge_tests.rs — those runs carry no grants and run
//! under the non-enforcing policy default, per spec §5.1: which
//! classes a context requires is policy data supplied per
//! composition). Every test here runs with
//! `enforce_permissions = true`, where the gate fails closed.
//!
//! The seven, as the spec states them:
//! * EA-T1 UNGRANTED-CLASS-REFUSED — a CorrectEvidence proposal
//!   with no grant_ref, and a second whose grant_ref names a
//!   QueryExpansion-only grant: both Reject{PERMISSION-01}, neither
//!   applies, the journal holds both proposals, both refusals, and
//!   the checked grant ids. (A third arm — an expired grant — is
//!   added; a valid-grant positive control closes the test.)
//! * EA-T2 GRANT-CHAIN-REPLAYABLE — after a run mixing grants, a
//!   revocation, an acceptance, and refusals, a reader given only
//!   the journal bytes reconstructs, for every decision, the exact
//!   grant (or absence) it was checked against, and re-derives the
//!   gate's grant-side verdict from the folded prefix state alone.
//! * EA-T3 MEET-INHERITANCE — E1 holds {LI}, E2 holds {LI, CP}; a
//!   PromoteOpinion over the conclusion fed by both is refused
//!   naming E1 as the binding input, while the same proposal over a
//!   conclusion fed only by E2-class inputs passes the authority
//!   gate and is evaluated on its merits (here: it reaches the
//!   slice's Part-3 kind gate — the permission layer is proven
//!   without smuggling Part 3 application semantics in).
//! * EA-T4 REVOCATION-EPOCH — grant issued at N, exercised at N+1,
//!   revoked at N+2: a proposal at N+3 under the same grant_ref is
//!   refused; the N+1 decision stands.
//! * EA-T5 NO-SILENT-WIDENING — a proposal declaring
//!   LogicalInference whose target is effect-wired (policy data:
//!   its application fires a counted effect sink): refused with
//!   the widening named; the sink never fires. Declared Execution
//!   plus an Execution grant lands on its merits.
//! * EA-T6 DETERMINISM-UNDER-GRANTS — the design's T3 permutation
//!   harness with grant issuance interleaved: the selection
//!   sequence, refusal set, and decision-chain digests are
//!   identical across all 720 arrival permutations, and the
//!   engine-level arm is identical across sequential / parallel-4
//!   backends. (As in T3, the merge journal's event order preserves
//!   true arrival order as provenance; the assertion is on the
//!   decision chain, which is what selection produces.)
//! * EA-T7 CONTEXT-EQUIVALENCE — a grant for (W1, S, A) presented
//!   for a target in (W2, S, A): refused under PERMISSION-01 with
//!   the context mismatch named.

use graphapp::merge::{
    application_message, Conflict, EvidenceClass, EvidenceRef, Governor, GovernorPolicy, Grant,
    GrantScope, GraphSnapshot, MergeEvent, MergeJournal, MergeKind, MergeProposal, NodeSnapshot,
    PermissionClass, PreferenceKey, ProposalPayload, PropositionContext, Verdict,
};
use graphapp::selfcorrect::{run_until_quiet, ScGraph, SelfCorrect};
use graphapp::sha256::sha256;
use graphapp::{Engine, ParallelBackend, SequentialBackend};
use std::collections::{BTreeMap, BTreeSet};

// ---------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------

/// The issuer id used throughout (spec §1.4: each class has its own
/// granting authority; the governor records the issuer, the
/// composition vouches for it).
const ISSUER: u32 = 1;

fn ext_refs(n: u8, seed: u8) -> Vec<EvidenceRef> {
    (0..n)
        .map(|i| EvidenceRef {
            digest: sha256(&[seed, i]),
            class: EvidenceClass::External,
        })
        .collect()
}

/// The hand-built 5-node graph of the merge tests: evidence A=0,
/// B=1; X=2 deps [0]; Y=3 deps [1]; Z=4 deps [2].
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

/// The enforcing composition: PERMISSION-01 on, everything else at
/// the merge slice's working defaults.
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

/// Assert a proposal's latest decision is a PERMISSION-01 refusal
/// and return its reason.
fn assert_permission_refused(gov: &Governor, p: &MergeProposal) -> String {
    let d = gov
        .journal()
        .decision_for(&p.proposal_id)
        .expect("the proposal was decided");
    match &d.verdict {
        Verdict::Reject { reason, rule } => {
            assert_eq!(rule, "PERMISSION-01", "refusal names the gate rule");
            assert!(
                d.conflicts.contains(&Conflict::PolicyViolation {
                    rule: "PERMISSION-01".to_string()
                }),
                "the refusal carries the PERMISSION-01 conflict record"
            );
            reason.clone()
        }
        other => panic!("expected Reject{{PERMISSION-01}}, got {other:?}"),
    }
}

// ---------------------------------------------------------------------
// EA-T1 UNGRANTED-CLASS-REFUSED
// ---------------------------------------------------------------------

#[test]
fn ea_t1_ungranted_class_refused() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut gov = Governor::new(enforcing_policy());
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
        Some(2), // in force for ticks 1..2 only
        None,
    );
    let good = grant(
        7,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    gov.issue_grant(1, qe.clone());
    gov.issue_grant(1, expired.clone());
    gov.issue_grant(1, good.clone());

    // (a) No grant_ref at all: the born-candidate default is the
    // empty grant set, and an empty set covers nothing.
    let p_none = correct(7, 0, 111, 0, ext_refs(1, 0xA1));
    // (b) A grant_ref naming a QueryExpansion-only grant:
    // QueryExpansion does not imply LogicalInference — the
    // implication graph between classes is empty (spec §1.3).
    let p_qe = correct(9, 0, 222, 0, ext_refs(1, 0xB2)).with_grant_ref(Some(qe.grant_id));
    // (c) An expired LogicalInference grant: in force at tick 1,
    // selection runs at tick 3.
    let p_exp = correct(5, 1, 333, 0, ext_refs(1, 0xC3)).with_grant_ref(Some(expired.grant_id));

    gov.submit(2, p_none.clone());
    gov.submit(2, p_qe.clone());
    gov.submit(3, p_exp.clone());
    let decisions = gov.select(3, &snap, &no_digests());
    assert_eq!(
        decisions.len(),
        3,
        "all three are decided by the gate, before any other pass"
    );

    for (p, checked) in [
        (&p_none, None),
        (&p_qe, Some(qe.grant_id)),
        (&p_exp, Some(expired.grant_id)),
    ] {
        assert_permission_refused(&gov, p);
        let d = gov.journal().decision_for(&p.proposal_id).unwrap();
        assert_eq!(
            d.grant_checked, checked,
            "the journal records the checked grant id (or its absence)"
        );
        assert!(
            !gov.is_pending(&p.proposal_id) && !gov.is_applied(&p.proposal_id),
            "a refused proposal neither stays pending nor applies"
        );
    }
    // The journal contains all three proposals and all three
    // refusals — refusals are decisions, with the same permanence
    // as acceptances (spec §4.2).
    assert_eq!(gov.journal().proposals().len(), 3);
    assert_eq!(gov.journal().decisions().len(), 3);

    // Positive control: the same correction under a valid
    // LogicalInference grant passes the gate and lands — the gate
    // refuses unproven authority, not corrections.
    let p_ok = correct(7, 0, 111, 0, ext_refs(1, 0xA1)).with_grant_ref(Some(good.grant_id));
    gov.submit(4, p_ok.clone());
    let d = gov.select(4, &snap, &no_digests());
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].verdict, Verdict::Accept);
    assert_eq!(d[0].grant_checked, Some(good.grant_id));
}

// ---------------------------------------------------------------------
// EA-T2 GRANT-CHAIN-REPLAYABLE
// ---------------------------------------------------------------------

#[test]
fn ea_t2_grant_chain_replayable() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut gov = Governor::new(enforcing_policy());
    let ctx = PropositionContext::default();
    let li = grant(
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
    gov.issue_grant(1, li.clone());
    gov.issue_grant(1, cp.clone());

    // Accepted under the LI grant at tick 2, applied.
    let good = correct(7, 0, 111, 0, ext_refs(1, 0xA1)).with_grant_ref(Some(li.grant_id));
    gov.submit(2, good.clone());
    let ds = gov.select(2, &snap, &no_digests());
    assert_eq!(ds[0].verdict, Verdict::Accept);
    gov.mark_applied(2, &good.proposal_id);

    // The CP grant is revoked at tick 3; a promotion under it at
    // tick 4 is refused.
    gov.revoke_grant(3, &cp.grant_id);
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
    gov.submit(4, promo.clone());
    assert_permission_refused_after(&mut gov, 4, &snap, &promo);

    // An ungranted correction at tick 5 is refused, its absence of
    // grant on the record.
    let bare = correct(9, 1, 222, 0, ext_refs(1, 0xB2));
    gov.submit(5, bare.clone());
    assert_permission_refused_after(&mut gov, 5, &snap, &bare);

    // ---- The reader: journal bytes alone, nothing else. ----
    let bytes = gov.journal().to_bytes();
    let reader = MergeJournal::from_bytes(&bytes).expect("journal bytes verify and decode");
    assert_eq!(reader.head_digest(), gov.journal().head_digest());

    // Fold the prefix event by event, exactly as a reader who
    // never saw the run must: proposals, issued grants, revocations
    // — all as-of each decision.
    let mut proposals: BTreeMap<[u8; 32], MergeProposal> = BTreeMap::new();
    let mut issued: BTreeMap<[u8; 32], Grant> = BTreeMap::new();
    let mut decisions_seen = 0usize;
    for ev in reader.events() {
        match ev {
            MergeEvent::ProposalReceived { proposal, .. } => {
                proposals.insert(proposal.proposal_id, proposal.clone());
            }
            MergeEvent::GrantIssued { grant, .. } => {
                issued.insert(grant.grant_id, grant.clone());
            }
            MergeEvent::GrantRevoked { grant_id, .. } => {
                issued.remove(grant_id);
            }
            MergeEvent::DecisionSealed { decision, .. } => {
                decisions_seen += 1;
                let p = proposals
                    .get(&decision.proposal_id)
                    .expect("every decision's proposal precedes it in the journal");
                // The exact grant (or absence) the decision was
                // checked against is on the record.
                assert_eq!(
                    decision.grant_checked, p.grant_ref,
                    "the sealed record names exactly the grant the proposal claimed"
                );
                // Re-derive the gate's grant-side verdict from the
                // folded state alone: a claimed grant covers the
                // proposal iff it is live at this prefix and matches
                // class, subject, and context.
                let covered = match p.grant_ref {
                    None => false,
                    Some(id) => issued.get(&id).is_some_and(|g| {
                        g.permission_class == p.kind.permission_class()
                            && g.subject == p.proposer
                            && g.context.equivalent(&p.context)
                    }),
                };
                let refused = matches!(
                    &decision.verdict,
                    Verdict::Reject { rule, .. } if rule == "PERMISSION-01"
                );
                if refused {
                    assert!(
                        !covered,
                        "a PERMISSION-01 refusal must be justified by the folded prefix state"
                    );
                } else {
                    assert!(
                        covered,
                        "a decision that passed the gate must show a covering grant in the folded prefix"
                    );
                }
            }
            _ => {}
        }
    }
    assert_eq!(decisions_seen, 3, "acceptance + two refusals, all replayed");
    assert_eq!(decisions_seen, reader.decisions().len());
}

/// Select once and assert the proposal was refused at
/// PERMISSION-01 (helper keeping EA-T2's narrative linear).
fn assert_permission_refused_after(
    gov: &mut Governor,
    tick: u64,
    snap: &GraphSnapshot,
    p: &MergeProposal,
) {
    let ds = gov.select(tick, snap, &no_digests());
    assert_eq!(ds.len(), 1, "the round decides exactly the one proposal");
    assert_permission_refused(gov, p);
}

// ---------------------------------------------------------------------
// EA-T3 MEET-INHERITANCE
// ---------------------------------------------------------------------

#[test]
fn ea_t3_meet_inheritance() {
    // Nodes 0, 1 are evidence; node 2 is a conclusion fed by both;
    // node 3 is a conclusion fed only by node 1.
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

    // The holdings of the material itself (target-scoped grants,
    // spec §1.3): E1 (node 0) holds {LogicalInference}; E2 (node 1)
    // holds {LogicalInference, CanonicalPromotion-eligible scope}.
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
    // The promoter's own authority is impeccable: a context-wide
    // CanonicalPromotion grant. Meet-inheritance must refuse anyway
    // — the restriction lives in the material, not the proposer.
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
    let over_both = promote(2);
    let over_e2_only = promote(3);
    gov.submit(2, over_both.clone());
    gov.submit(2, over_e2_only.clone());
    gov.select(2, &snap, &no_digests());

    // The conclusion fed by E1 and E2: its effective holding is the
    // meet {LI} — E1's restriction binds — so promotion is refused
    // and the refusal names the binding input.
    let reason = assert_permission_refused(&gov, &over_both);
    assert!(
        reason.contains("meet-inheritance") && reason.contains("input 0"),
        "the refusal names the binding input (E1 = node 0): {reason}"
    );

    // The conclusion fed only by E2-class inputs: its effective
    // holding contains CanonicalPromotion, so the authority gate
    // passes it and it is evaluated on its merits — in this slice
    // its merits end at the Part-3 kind gate, a different rule from
    // a different layer. The permission layer is what was on trial.
    let d = gov
        .journal()
        .decision_for(&over_e2_only.proposal_id)
        .unwrap();
    match &d.verdict {
        Verdict::Reject { rule, .. } => assert_eq!(
            rule, "kind-not-admitted",
            "a fully-granted promotion reaches the ordinary gates, not the authority gate"
        ),
        other => panic!("expected the Part-3 kind gate to decide, got {other:?}"),
    }
    assert_eq!(d.grant_checked, Some(promoter.grant_id));
}

// ---------------------------------------------------------------------
// EA-T4 REVOCATION-EPOCH
// ---------------------------------------------------------------------

#[test]
fn ea_t4_revocation_epoch() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut gov = Governor::new(enforcing_policy());
    // Issued at tick N=10.
    let g = grant(
        7,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        PropositionContext::default(),
        10,
    );
    gov.issue_grant(10, g.clone());
    assert!(gov.grant_live(&g.grant_id));

    // Exercised successfully at N+1.
    let a = correct(7, 0, 111, 0, ext_refs(1, 0xA1)).with_grant_ref(Some(g.grant_id));
    gov.submit(11, a.clone());
    let ds = gov.select(11, &snap, &no_digests());
    assert_eq!(
        ds[0].verdict,
        Verdict::Accept,
        "the grant covers the exercise at N+1"
    );

    // Revoked at N+2.
    gov.revoke_grant(12, &g.grant_id);
    assert!(!gov.grant_live(&g.grant_id));

    // A proposal at N+3 under the same grant_ref is refused.
    let b = correct(7, 0, 222, 0, ext_refs(1, 0xB2)).with_grant_ref(Some(g.grant_id));
    gov.submit(13, b.clone());
    let ds = gov.select(13, &snap, &no_digests());
    assert_eq!(ds.len(), 1);
    let reason = assert_permission_refused(&gov, &b);
    assert!(
        reason.contains("revoked"),
        "the refusal names the revocation: {reason}"
    );

    // The N+1 decision stands: revocation is prospective, history
    // is not rewritten (the as-of rule).
    let da = gov.journal().decision_for(&a.proposal_id).unwrap();
    assert_eq!(da.verdict, Verdict::Accept);
    assert_eq!(da.grant_checked, Some(g.grant_id));
}

// ---------------------------------------------------------------------
// EA-T5 NO-SILENT-WIDENING
// ---------------------------------------------------------------------

#[test]
fn ea_t5_no_silent_widening() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    // The harness wires conclusion node 3 to a counted effect sink:
    // policy data declares the wiring, so a proposal landing on
    // node 3 exercises Execution whatever its kind implies.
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
    // Declares LogicalInference (the kind's default) and holds a
    // valid LogicalInference grant — and would still trigger an
    // effect on application. A declared inference class never
    // produces an execution, silently or otherwise.
    let widening = base.clone().with_grant_ref(Some(li.grant_id));
    assert_eq!(widening.permission_class, PermissionClass::LogicalInference);
    gov.submit(2, widening.clone());
    let ds = gov.select(2, &snap, &no_digests());
    assert_eq!(ds.len(), 1);
    let reason = assert_permission_refused(&gov, &widening);
    assert!(
        reason.contains("no-silent-widening") && reason.contains("Execution"),
        "the refusal names the widening and the exercised class: {reason}"
    );
    // The counted effect sink never fired: nothing was accepted,
    // nothing applied.
    let sink_fires = gov
        .journal()
        .events()
        .iter()
        .filter(|e| matches!(e, MergeEvent::MergeApplied { .. }))
        .count();
    assert_eq!(
        sink_fires, 0,
        "no application, so the effect sink count stays at zero"
    );
    assert!(!gov.is_applied(&widening.proposal_id));

    // The honest path: declare Execution, hold an Execution grant —
    // the gate passes and the proposal is decided on its merits.
    let declared = base
        .with_permission_class(PermissionClass::Execution)
        .with_grant_ref(Some(ec.grant_id));
    gov.submit(3, declared.clone());
    let ds = gov.select(3, &snap, &no_digests());
    assert_eq!(ds.len(), 1);
    assert_eq!(ds[0].verdict, Verdict::Accept);
    assert_eq!(ds[0].grant_checked, Some(ec.grant_id));
}

// ---------------------------------------------------------------------
// EA-T6 DETERMINISM-UNDER-GRANTS
// ---------------------------------------------------------------------

/// The design's T3 proposal set, with each proposer's grant
/// attached. p6 sits in a divergent time window while its
/// proposer's grant covers the default context — a PERMISSION-01
/// refusal in every permutation, so the refusal set is exercised
/// alongside the acceptances.
fn ea_t6_fixture() -> (Vec<MergeProposal>, Vec<(u32, Grant)>) {
    let ctx = PropositionContext::default();
    let grants: Vec<(u32, Grant)> = [7u32, 9, 8]
        .iter()
        .map(|&s| {
            (
                s,
                grant(
                    s,
                    PermissionClass::LogicalInference,
                    GrantScope::ContextWide,
                    ctx,
                    1,
                ),
            )
        })
        .collect();
    let g = |s: u32| grants.iter().find(|(x, _)| *x == s).unwrap().1.grant_id;

    let p1 = correct(7, 0, 100, 0, ext_refs(1, 0x11)).with_grant_ref(Some(g(7)));
    let p2 = correct(9, 0, 200, 0, ext_refs(2, 0x22)).with_grant_ref(Some(g(9)));
    let p3 = MergeProposal::new(
        7,
        MergeKind::CorrectEvidence,
        1,
        ctx,
        ProposalPayload::SetValue { new_value: 300 },
        0,
        None,
        ext_refs(1, 0x33),
        vec![p1.proposal_id],
    )
    .with_grant_ref(Some(g(7)));
    let p4 = MergeProposal::new(
        8,
        MergeKind::EditDependencies,
        4,
        ctx,
        ProposalPayload::EditDeps {
            new_deps: vec![2, 3],
        },
        0,
        None,
        ext_refs(1, 0x44),
        Vec::new(),
    )
    .with_grant_ref(Some(g(8)));
    let p5 = MergeProposal::new(
        8,
        MergeKind::CorrectEvidence,
        0,
        ctx,
        ProposalPayload::SetValue { new_value: 999 },
        0,
        Some(p2.proposal_id),
        ext_refs(1, 0x55),
        Vec::new(),
    )
    .with_grant_ref(Some(g(8)));
    let p6 = MergeProposal::new(
        8,
        MergeKind::CorrectEvidence,
        1,
        PropositionContext {
            time_window: 9,
            ..Default::default()
        },
        ProposalPayload::SetValue { new_value: 400 },
        0,
        None,
        ext_refs(1, 0x66),
        Vec::new(),
    )
    .with_grant_ref(Some(g(8)));
    (vec![p1, p2, p3, p4, p5, p6], grants)
}

fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let head = rest.remove(i);
        for mut tail in permutations(&rest) {
            let mut v = vec![head.clone()];
            v.append(&mut tail);
            out.push(v);
        }
    }
    out
}

/// One governor run over a submission order, with grant issuance
/// interleaved: a proposer's grant is issued just before their
/// first proposal arrives. Returns the decision chain as
/// (proposal_id, verdict, preference_fired, grant_checked, digest).
type EaDecision = (
    [u8; 32],
    Verdict,
    Option<PreferenceKey>,
    Option<[u8; 32]>,
    [u8; 32],
);

fn ea_t6_run(order: &[MergeProposal], grants: &[(u32, Grant)]) -> Vec<EaDecision> {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut policy = enforcing_policy();
    policy.authority = vec![(7, 10), (9, 1), (8, 5)];
    let mut gov = Governor::new(policy);
    let mut issued: BTreeSet<u32> = BTreeSet::new();
    for p in order {
        if issued.insert(p.proposer) {
            let g = &grants.iter().find(|(s, _)| *s == p.proposer).unwrap().1;
            gov.issue_grant(1, g.clone());
        }
        gov.submit(1, p.clone());
    }
    let mut seq = Vec::new();
    for round in 1..=2u64 {
        let decisions = gov.select(round, &snap, &no_digests());
        for d in &decisions {
            seq.push((
                d.proposal_id,
                d.verdict.clone(),
                d.preference_fired,
                d.grant_checked,
                d.digest,
            ));
            if d.verdict == Verdict::Accept {
                gov.mark_applied(round, &d.proposal_id);
            }
        }
    }
    seq
}

#[test]
fn ea_t6_determinism_under_grants() {
    let (props, grants) = ea_t6_fixture();
    let perms = permutations(&props);
    assert_eq!(perms.len(), 720, "6 proposals, every arrival permutation");
    let reference = ea_t6_run(&perms[0], &grants);
    assert!(!reference.is_empty());
    // The reference run exercises both sides of the gate: at least
    // one acceptance, and p6's context-mismatch PERMISSION-01
    // refusal (checked grants recorded on both).
    let p6 = &props[5];
    assert!(reference.iter().any(|(id, v, _, _, _)| {
        *id == p6.proposal_id
            && matches!(v, Verdict::Reject { rule, .. } if rule == "PERMISSION-01")
    }));
    assert!(reference
        .iter()
        .any(|(_, v, _, _, _)| *v == Verdict::Accept));
    assert!(reference.iter().all(|(id, _, _, checked, _)| *checked
        == props
            .iter()
            .find(|p| p.proposal_id == *id)
            .unwrap()
            .grant_ref));
    for perm in &perms[1..] {
        assert_eq!(
            ea_t6_run(perm, &grants),
            reference,
            "selection sequence, refusal set, and decision chain must not depend on arrival order or on when grants were issued"
        );
    }

    // Engine-level, sequential and parallel-4, both submission
    // orders — as in T3, the engine journal digest sequences are
    // identical, because selection (not arrival) decided what
    // applied, now with the authority gate in the loop.
    let engine_runs: Vec<Vec<[u8; 32]>> = vec![
        ea_t6_engine_run(SequentialBackend, false),
        ea_t6_engine_run(SequentialBackend, true),
        ea_t6_engine_run(ParallelBackend::new(4), false),
        ea_t6_engine_run(ParallelBackend::new(4), true),
    ];
    for run in &engine_runs[1..] {
        assert_eq!(
            run, &engine_runs[0],
            "engine journal digests identical across backends and arrival orders"
        );
    }
}

/// One engine-level EA-T6 run: T3's contention through the governor
/// under an enforcing policy, both proposals carrying their grants.
fn ea_t6_engine_run<B: graphapp::Backend>(backend: B, swapped: bool) -> Vec<[u8; 32]> {
    let g = small_graph();
    let closure = g.clone();
    let mut eng =
        Engine::<SelfCorrect, B, 16>::new(SelfCorrect::new(g.clone()), backend, 5, move |id| {
            SelfCorrect::initial_state(&closure, id)
        });
    run_until_quiet(&mut eng, 100);
    let mut policy = enforcing_policy();
    policy.authority = vec![(7, 10), (9, 1)];
    let mut gov = Governor::new(policy);
    let ctx = PropositionContext::default();
    let g7 = grant(
        7,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    let g9 = grant(
        9,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        ctx,
        1,
    );
    gov.issue_grant(eng.tick_count(), g7.clone());
    gov.issue_grant(eng.tick_count(), g9.clone());
    let a = correct(7, 0, 111, 0, ext_refs(1, 0xA1)).with_grant_ref(Some(g7.grant_id));
    let b = correct(9, 0, 222, 0, ext_refs(3, 0xB2)).with_grant_ref(Some(g9.grant_id));
    if swapped {
        gov.submit(eng.tick_count(), b.clone());
        gov.submit(eng.tick_count(), a.clone());
    } else {
        gov.submit(eng.tick_count(), a.clone());
        gov.submit(eng.tick_count(), b.clone());
    }
    let snap = GraphSnapshot::from_engine(&eng, gov.dep_overrides());
    let digests: BTreeSet<[u8; 32]> = eng.journal().iter().map(|r| r.digest).collect();
    let decisions = gov.select(eng.tick_count(), &snap, &digests);
    assert_eq!(decisions.len(), 2);
    for d in &decisions {
        if d.verdict == Verdict::Accept {
            let p = gov.journal().proposal(&d.proposal_id).unwrap().clone();
            let msg = application_message(&p).expect("winner is a correction");
            assert!(eng.inject(p.target, msg));
            gov.mark_applied(eng.tick_count(), &d.proposal_id);
        }
    }
    run_until_quiet(&mut eng, 100);
    assert_eq!(
        eng.states()[0].value,
        111,
        "authority winner lands on every backend/order"
    );
    eng.journal().iter().map(|r| r.digest).collect()
}

// ---------------------------------------------------------------------
// EA-T7 CONTEXT-EQUIVALENCE
// ---------------------------------------------------------------------

#[test]
fn ea_t7_context_equivalence() {
    let snap = GraphSnapshot::from_sc_graph(&small_graph());
    let mut gov = Governor::new(enforcing_policy());
    let w1 = PropositionContext {
        time_window: 1,
        ..Default::default()
    };
    let w2 = PropositionContext {
        time_window: 2,
        ..Default::default()
    };
    // A grant issued for (W1, S, A) — Addendum-1 context identity.
    let g = grant(
        7,
        PermissionClass::LogicalInference,
        GrantScope::ContextWide,
        w1,
        1,
    );
    gov.issue_grant(1, g.clone());

    // Presented for a target in (W2, S, A): a different context is
    // a different proposition, at the authority layer as well as
    // the truth layer — refused, with the mismatch named.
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
    .with_grant_ref(Some(g.grant_id));
    gov.submit(2, wrong.clone());
    let ds = gov.select(2, &snap, &no_digests());
    assert_eq!(ds.len(), 1);
    let reason = assert_permission_refused(&gov, &wrong);
    assert!(
        reason.contains("context mismatch")
            && reason.contains("time_window 1")
            && reason.contains("time_window 2"),
        "the refusal names both contexts: {reason}"
    );

    // The same grant in its own context: accepted.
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
    .with_grant_ref(Some(g.grant_id));
    gov.submit(3, right.clone());
    let ds = gov.select(3, &snap, &no_digests());
    assert_eq!(ds.len(), 1);
    assert_eq!(ds[0].verdict, Verdict::Accept);
}
